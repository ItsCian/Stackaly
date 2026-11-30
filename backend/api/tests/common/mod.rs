//! Helpers shared by every integration test file.
//!
//! Why `tests/common/mod.rs` and not `tests/common.rs`?
//! Cargo compiles EVERY `.rs` file directly in `tests/` as its own test
//! binary. `common.rs` would show up in `cargo test` as a crate with
//! "0 tests". Files in a sub-folder are not picked up, so `common/mod.rs`
//! is only compiled when a test file says `mod common;`.

// Each test file uses a different subset of these helpers. Without this,
// every file would warn "function is never used" for the ones it skips.
#![allow(dead_code)]

use api::{
    build_app,
    entities::{companies, sessions, users},
    state::AppState,
};
use axum::{
    Router,
    body::Body,
    extract::connect_info::MockConnectInfo,
    http::{Request, StatusCode, header},
    response::Response,
};
use http_body_util::BodyExt;
use sea_orm::{ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter};
use serde_json::{Value, json};
use std::net::SocketAddr;
use tower::ServiceExt;
use uuid::Uuid;

/// Password used for every account created through `register_body`.
pub const PASSWORD: &str = "a-long-password";

/// The app plus a direct database connection, to set up or check
/// data the API doesn't expose.
pub struct TestApp {
    pub router: Router,
    pub db: DatabaseConnection,
}

/// The client address every test request comes from (see `app()`).
pub const TEST_CLIENT: &str = "127.0.0.1:50000";

/// Builds the app like main.rs, connected to the test database.
///
/// Each call creates a new AppState, so each test gets its OWN rate-limit
/// counters: tests running in parallel never use up each other's quota.
pub async fn app() -> TestApp {
    dotenvy::dotenv().ok();
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must be set (run the tests with `just test`)");
    let db =
        sea_orm::Database::connect(&url).await.expect("failed to connect to the test database");

    let router = build_app(AppState::new(db.clone(), false))
        // In production, main.rs gives every request its TCP peer address
        // (ConnectInfo). `oneshot` has no TCP connection, so this layer
        // provides a fake one. A request can still override it with its
        // own ConnectInfo extension (see `login_from` in security.rs).
        .layer(MockConnectInfo(TEST_CLIENT.parse::<SocketAddr>().unwrap()));

    TestApp { router, db }
}

// ── Unique test data ────────────────────────────────────────────────
// Every test creates its own email and VAT number, so tests can run in
// parallel and the test database never needs to be emptied.

/// A random VAT number that passes `normalize_vat`:
/// "BE" + 8-digit base starting with 0 or 1 + 2-digit mod-97 checksum.
pub fn unique_vat() -> String {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).unwrap();
    let base = u64::from_le_bytes(bytes) % 20_000_000; // 0..=19_999_999
    let check = 97 - (base % 97);
    format!("BE{base:08}{check:02}") // :08 keeps the leading zeros
}

/// An email no other test uses.
pub fn unique_email() -> String {
    format!("owner-{}@example.com", Uuid::now_v7())
}

/// A valid register body with the given email and VAT number.
pub fn register_body(email: &str, vat: &str) -> Value {
    json!({
        "email": email,
        "password": PASSWORD,
        "first_name": "Test",
        "last_name": "Owner",
        "company": {
            "legal_name": "Register Test",
            "vat_number": vat,
            "street": "Rue Test 1",
            "postal_code": "1348",
            "city": "Louvain-la-Neuve",
            "country": "BE"
        }
    })
}

// ── HTTP ────────────────────────────────────────────────────────────

/// Sends one request, with an optional JSON body and an optional session cookie.
pub async fn send(
    app: &TestApp,
    method: &str,
    uri: &str,
    body: Option<Value>,
    cookie: Option<&str>,
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(cookie) = cookie {
        builder = builder.header(header::COOKIE, cookie);
    }
    let request = match body {
        Some(json) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap();

    app.router.clone().oneshot(request).await.unwrap()
}

/// Reads a response body as JSON.
pub async fn body_json(response: Response) -> Value {
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Keeps only "session=<token>" from a Set-Cookie header,
/// dropping the attributes after the first ';'.
pub fn session_cookie(response: &Response) -> String {
    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    set_cookie.split(';').next().unwrap().to_string()
}

// ── Accounts and sessions ───────────────────────────────────────────

/// Registers a fresh owner (with their own company) and returns (email, session cookie).
pub async fn register_owner(app: &TestApp) -> (String, String) {
    let email = unique_email();
    let response =
        send(app, "POST", "/api/auth/register", Some(register_body(&email, &unique_vat())), None)
            .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let cookie = session_cookie(&response);
    (email, cookie)
}

/// Tries to log in and returns the whole response (status, cookie, body).
pub async fn login(app: &TestApp, email: &str, password: &str) -> Response {
    send(
        app,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": email, "password": password })),
        None,
    )
    .await
}

/// Tries to log in and returns only the HTTP status.
pub async fn login_status(app: &TestApp, email: &str, password: &str) -> StatusCode {
    login(app, email, password).await.status()
}

// ── Direct database reads ───────────────────────────────────────────

/// Looks up a company by its (normalized) VAT number.
pub async fn company_by_vat(app: &TestApp, vat: &str) -> Option<companies::Model> {
    companies::Entity::find()
        .filter(companies::Column::VatNumber.eq(vat))
        .one(&app.db)
        .await
        .unwrap()
}

/// Looks up a user by email.
pub async fn user_by_email(app: &TestApp, email: &str) -> Option<users::Model> {
    users::Entity::find().filter(users::Column::Email.eq(email)).one(&app.db).await.unwrap()
}

/// Every session of this user.
pub async fn sessions_of(app: &TestApp, email: &str) -> Vec<sessions::Model> {
    let user = user_by_email(app, email).await.unwrap();
    sessions::Entity::find()
        .filter(sessions::Column::UserId.eq(user.id))
        .all(&app.db)
        .await
        .unwrap()
}

/// The only session of this user (a freshly registered owner has exactly one).
pub async fn only_session(app: &TestApp, email: &str) -> sessions::Model {
    let mut sessions = sessions_of(app, email).await;
    assert_eq!(sessions.len(), 1, "expected exactly one session");
    sessions.pop().unwrap()
}
