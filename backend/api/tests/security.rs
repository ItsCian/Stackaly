//! Authentication security tests (US-02.4 / STA-6), against a real Postgres.
//! Run with `just test`.
//!
//! Reduces risk R4 (security flaw in custom-built authentication).
//! Each section maps to one line of the STA-6 checklist. Each test is
//! written from the ATTACKER's point of view: "what could someone try,
//! and does the API refuse it?"
//!
//! Already covered elsewhere (not repeated here):
//! - hashing: unit tests in src/auth/password.rs and src/auth/token.rs
//! - lockout after 5 failures, counter reset, expired lock, idle timeout,
//!   suspended company: tests/auth.rs
//! - CSRF header logic in isolation: unit tests in src/csrf.rs
//! - rate limiter and client IP logic in isolation: unit tests in
//!   src/rate_limit.rs and src/client_ip.rs

mod common;

use std::net::SocketAddr;

use api::{
    auth::token::hash_token,
    entities::{memberships, sessions, users},
    rate_limit::{LOGIN_FAILURES_PER_IP, LOGIN_WINDOW, REGISTRATIONS_PER_IP},
};
use axum::{
    body::Body,
    extract::ConnectInfo,
    http::{Request, StatusCode, header},
    response::Response,
};
use chrono::{Duration, Utc};
use common::*;
use sea_orm::{ActiveModelTrait, EntityTrait, IntoActiveModel, Set};
use serde_json::json;
use tower::ServiceExt;

// ── Helpers specific to this file ───────────────────────────────────

/// Sends a request with extra headers, to pretend to be a browser on
/// another site (Sec-Fetch-Site, Origin...). `send()` can't add headers.
async fn send_with_headers(
    app: &TestApp,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
    headers: &[(&str, &str)],
) -> Response {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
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

/// Changes one user row directly in the DB (disable, lock, change password...).
/// `edit` receives the ActiveModel: set the fields you want, the rest is kept.
async fn edit_user(app: &TestApp, email: &str, edit: impl FnOnce(&mut users::ActiveModel)) {
    let mut user = user_by_email(app, email).await.unwrap().into_active_model();
    edit(&mut user);
    user.update(&app.db).await.unwrap();
}

/// Status of GET /auth/me with this cookie: the simplest "is this session alive?" probe.
async fn me_status(app: &TestApp, cookie: &str) -> StatusCode {
    send(app, "GET", "/api/auth/me", None, Some(cookie)).await.status()
}

// ════════════════════════════════════════════════════════════════════
// 1. LOGIN: no account enumeration
// ════════════════════════════════════════════════════════════════════
// OWASP: "respond with a generic error message regardless of whether the
// user ID or password was incorrect". Comparing the STATUS isn't enough:
// a different message or code in the body would leak the same information.

#[tokio::test]
async fn wrong_password_is_rejected() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    let response = login(&app, &email, "wrong-password").await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    // No cookie at all on a failed login: nothing for an attacker to reuse
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    assert_eq!(body_json(response).await["code"], "invalid_credentials");
}

#[tokio::test]
async fn unknown_email_looks_like_wrong_password() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    let wrong_password = login(&app, &email, "wrong-password").await;
    let unknown_email = login(&app, &unique_email(), "wrong-password").await;

    assert_eq!(wrong_password.status(), unknown_email.status());
    // Whole JSON body compared: same code AND same message
    assert_eq!(body_json(wrong_password).await, body_json(unknown_email).await);
}

#[tokio::test]
async fn locked_account_looks_like_wrong_password() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;
    let wrong_password = body_json(login(&app, &email, "wrong-password").await).await;

    edit_user(&app, &email, |u| {
        u.locked_until = Set(Some((Utc::now() + Duration::minutes(10)).into()));
    })
    .await;

    // Even with the RIGHT password, a locked account must not say "locked":
    // that would confirm to an attacker that the account exists.
    let locked = login(&app, &email, PASSWORD).await;
    assert_eq!(locked.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(body_json(locked).await, wrong_password);
}

#[tokio::test]
async fn attempts_while_locked_do_not_extend_the_lock() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..5 {
        login_status(&app, &email, "wrong-password").await;
    }
    let locked_until = user_by_email(&app, &email).await.unwrap().locked_until;
    assert!(locked_until.is_some(), "5 failures should lock the account");

    // If attempts during the lock were counted, an attacker could keep
    // the real user locked out forever just by retrying every few minutes.
    for _ in 0..5 {
        login_status(&app, &email, "wrong-password").await;
    }

    let user = user_by_email(&app, &email).await.unwrap();
    assert_eq!(user.locked_until, locked_until, "the lock end must not move");
    assert_eq!(user.failed_login_count, 0, "attempts while locked are not counted");
}

// ════════════════════════════════════════════════════════════════════
// 2. SESSIONS: creation and storage
// ════════════════════════════════════════════════════════════════════

/// Session fixation: if login reused the token the browser already had,
/// an attacker could plant a token, wait for the victim to log in with it,
/// then use it. A NEW token on every login makes the planted one useless.
#[tokio::test]
async fn login_always_issues_a_new_token() {
    let app = app().await;
    let (email, register_cookie) = register_owner(&app).await;

    // Log in while SENDING the existing cookie, like a browser would
    let response = send(
        &app,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": email, "password": PASSWORD })),
        Some(&register_cookie),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    assert_ne!(session_cookie(&response), register_cookie);
}

/// The DB stores only SHA-256(token). If the sessions table leaks (backup,
/// SQL injection somewhere), the hashes can't be put in a cookie.
#[tokio::test]
async fn session_token_is_stored_hashed() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;
    let raw_token = cookie.strip_prefix("session=").unwrap();

    let stored = only_session(&app, &email).await.token_hash;

    assert_ne!(stored, raw_token.as_bytes(), "the raw token must never be stored");
    assert_eq!(stored, hash_token(raw_token).to_vec());
}

// ════════════════════════════════════════════════════════════════════
// 3. LOGOUT
// ════════════════════════════════════════════════════════════════════

/// Logout must kill the session ON THE SERVER. Deleting the cookie alone
/// isn't enough: someone who copied it earlier could keep using it.
#[tokio::test]
async fn logout_invalidates_the_session() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;
    let session_id = only_session(&app, &email).await.id; // read it BEFORE logout

    let response = send(&app, "POST", "/api/auth/logout", None, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);

    // 1. Server side: the row is gone
    assert!(sessions::Entity::find_by_id(session_id).one(&app.db).await.unwrap().is_none());
    // 2. Attacker's view: the copied cookie is now useless
    assert_eq!(me_status(&app, &cookie).await, StatusCode::UNAUTHORIZED);
}

/// The browser is told to delete the cookie too (Max-Age=0).
#[tokio::test]
async fn logout_clears_the_cookie() {
    let app = app().await;
    let (_, cookie) = register_owner(&app).await;

    let response = send(&app, "POST", "/api/auth/logout", None, Some(&cookie)).await;

    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("session=;"), "cookie value must be emptied: {set_cookie}");
    assert!(set_cookie.contains("Max-Age=0"), "cookie must expire now: {set_cookie}");
}

/// Logging out twice, or without a session, is not an error.
#[tokio::test]
async fn logout_is_idempotent() {
    let app = app().await;
    let (_, cookie) = register_owner(&app).await;

    let first = send(&app, "POST", "/api/auth/logout", None, Some(&cookie)).await;
    let second = send(&app, "POST", "/api/auth/logout", None, Some(&cookie)).await;
    let anonymous = send(&app, "POST", "/api/auth/logout", None, None).await;

    assert_eq!(first.status(), StatusCode::NO_CONTENT);
    assert_eq!(second.status(), StatusCode::NO_CONTENT);
    assert_eq!(anonymous.status(), StatusCode::NO_CONTENT);
}

/// Logging out on one device (e.g. the shop's PC) doesn't log out the others.
#[tokio::test]
async fn logout_only_ends_this_session() {
    let app = app().await;
    let (email, first_device) = register_owner(&app).await;
    let second_device = session_cookie(&login(&app, &email, PASSWORD).await);

    send(&app, "POST", "/api/auth/logout", None, Some(&first_device)).await;

    assert_eq!(me_status(&app, &first_device).await, StatusCode::UNAUTHORIZED);
    assert_eq!(me_status(&app, &second_device).await, StatusCode::OK);
}

// ════════════════════════════════════════════════════════════════════
// 4. SESSION EXPIRY
// ════════════════════════════════════════════════════════════════════
// The idle timeout (30 min) is tested in tests/auth.rs. These cover the
// two other ways a session ends.

/// Absolute limit: even an active session dies 12 h after login.
#[tokio::test]
async fn session_past_absolute_expiry_is_rejected() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;

    // Only expires_at moves; last_seen_at stays fresh. So if this fails,
    // we know it's the ABSOLUTE rule that's broken, not the idle one.
    let mut session = only_session(&app, &email).await.into_active_model();
    session.expires_at = Set((Utc::now() - Duration::seconds(1)).into());
    session.update(&app.db).await.unwrap();

    assert_eq!(me_status(&app, &cookie).await, StatusCode::UNAUTHORIZED);
}

/// After a password change, sessions opened BEFORE it stop working.
/// That's what lets a user kick out someone who stole their password.
#[tokio::test]
async fn password_change_ends_older_sessions() {
    let app = app().await;
    let (email, old_cookie) = register_owner(&app).await;

    edit_user(&app, &email, |u| u.password_changed_at = Set(Utc::now().into())).await;
    assert_eq!(me_status(&app, &old_cookie).await, StatusCode::UNAUTHORIZED);

    // A session opened AFTER the change works normally
    let new_cookie = session_cookie(&login(&app, &email, PASSWORD).await);
    assert_eq!(me_status(&app, &new_cookie).await, StatusCode::OK);
}

// ════════════════════════════════════════════════════════════════════
// 5. DEACTIVATED USERS, MEMBERSHIPS AND COMPANIES
// ════════════════════════════════════════════════════════════════════

/// A disabled account can't log in. But it only says "disabled" to someone
/// who knows the password: with a wrong one, it's the generic error.
#[tokio::test]
async fn disabled_user_cannot_log_in() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;
    edit_user(&app, &email, |u| u.disabled_at = Set(Some(Utc::now().into()))).await;

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::FORBIDDEN);
    assert_eq!(login_status(&app, &email, "wrong-password").await, StatusCode::UNAUTHORIZED);
}

/// Disabling must take effect IMMEDIATELY, not at the next login:
/// a session already open must stop working on its next request.
#[tokio::test]
async fn disabling_a_user_ends_open_sessions() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;
    assert_eq!(me_status(&app, &cookie).await, StatusCode::OK);

    edit_user(&app, &email, |u| u.disabled_at = Set(Some(Utc::now().into()))).await;

    assert_eq!(me_status(&app, &cookie).await, StatusCode::FORBIDDEN);
}

/// Someone removed from a company keeps their account, but loses access
/// to that company right away, even in a session opened before.
#[tokio::test]
async fn removed_member_loses_company_access_immediately() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;
    let me = body_json(send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await).await;
    let company_id = me["company_id"].as_str().unwrap().to_owned();

    let user = user_by_email(&app, &email).await.unwrap();
    let membership = memberships::Entity::find_by_id((user.id, company_id.parse().unwrap()))
        .one(&app.db)
        .await
        .unwrap()
        .unwrap();
    let mut membership = membership.into_active_model();
    membership.deactivated_at = Set(Some(Utc::now().into()));
    membership.update(&app.db).await.unwrap();

    // Still logged in (the account is fine), but with no active company...
    let me = send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await;
    assert_eq!(me.status(), StatusCode::OK);
    assert!(body_json(me).await["company_id"].is_null());

    // ...so the company's data is out of reach (404: don't confirm it exists)
    let response =
        send(&app, "GET", &format!("/api/companies/{company_id}"), None, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

/// A closed company's users can't log in (same rule as suspended, tested in auth.rs).
#[tokio::test]
async fn closed_company_blocks_login() {
    let app = app().await;
    let email = unique_email();
    let vat = unique_vat();
    let response =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &vat)), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let mut company = company_by_vat(&app, &vat).await.unwrap().into_active_model();
    company.closed_at = Set(Some(Utc::now().into()));
    company.update(&app.db).await.unwrap();

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::FORBIDDEN);
}

// ════════════════════════════════════════════════════════════════════
// 6. REQUESTS WITHOUT A VALID SESSION
// ════════════════════════════════════════════════════════════════════

/// Every protected route refuses a request with no cookie, with a missing
/// session, and with a made-up token. Table-driven: when you add a
/// protected route, add one line here.
#[tokio::test]
async fn protected_routes_refuse_requests_without_a_valid_session() {
    let app = app().await;
    let (_, cookie) = register_owner(&app).await;
    let company_id = body_json(send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await).await
        ["company_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let company_uri = format!("/api/companies/{company_id}");

    // (method, uri, body). A valid body, so a 401 can only come from auth.
    let routes = [
        ("GET", "/api/auth/me".to_owned(), None),
        ("GET", company_uri.clone(), None),
        ("PATCH", company_uri.clone(), Some(json!({ "city": "Namur" }))),
        ("DELETE", company_uri.clone(), None),
    ];

    // A well-formed token (43 url-safe chars) that was never issued
    let forged = format!("session={}", "A".repeat(43));
    let bad_cookies = [None, Some("session="), Some(forged.as_str()), Some("other=value")];

    for (method, uri, body) in &routes {
        for bad_cookie in bad_cookies {
            let response = send(&app, method, uri, body.clone(), bad_cookie).await;
            assert_eq!(
                response.status(),
                StatusCode::UNAUTHORIZED,
                "{method} {uri} with cookie {bad_cookie:?} should be refused"
            );
        }
    }

    // And none of those attempts touched the company
    let response = send(&app, "GET", &company_uri, None, Some(&cookie)).await;
    assert_eq!(body_json(response).await["city"], "Louvain-la-Neuve");
}

// ════════════════════════════════════════════════════════════════════
// 7. CSRF
// ════════════════════════════════════════════════════════════════════
// Stackaly has no CSRF *token*. It uses SameSite=Strict cookies plus a
// middleware that checks headers set by the browser itself
// (Sec-Fetch-Site, or Origin vs Host on older browsers). OWASP lists this
// as a valid defense for an API that only serves its own front end.
// These tests prove the middleware is really mounted on the routes.

/// Login CSRF: a malicious site logs the victim into the ATTACKER's
/// account, so whatever the victim types next lands in the attacker's
/// account. Login must be protected even though it needs no session.
#[tokio::test]
async fn cross_site_login_is_blocked() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;
    let sessions_before = sessions_of(&app, &email).await.len();

    let response = send_with_headers(
        &app,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": email, "password": PASSWORD })),
        &[("sec-fetch-site", "cross-site")],
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert!(response.headers().get(header::SET_COOKIE).is_none());
    assert_eq!(sessions_of(&app, &email).await.len(), sessions_before, "no session created");
}

/// Forced logout from another site is blocked too (annoying, not dangerous,
/// but it shows the middleware covers every state-changing route).
#[tokio::test]
async fn cross_site_logout_is_blocked() {
    let app = app().await;
    let (_, cookie) = register_owner(&app).await;

    let response = send_with_headers(
        &app,
        "POST",
        "/api/auth/logout",
        None,
        &[("cookie", cookie.as_str()), ("sec-fetch-site", "cross-site")],
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
    assert_eq!(me_status(&app, &cookie).await, StatusCode::OK, "session must survive");
}

/// Older browsers don't send Sec-Fetch-Site: the Origin header is checked instead.
#[tokio::test]
async fn foreign_origin_is_blocked_without_fetch_metadata() {
    let app = app().await;
    let (_, cookie) = register_owner(&app).await;

    let response = send_with_headers(
        &app,
        "POST",
        "/api/auth/logout",
        None,
        &[("cookie", cookie.as_str()), ("origin", "https://evil.example"), ("host", "stackaly.be")],
    )
    .await;

    assert_eq!(response.status(), StatusCode::FORBIDDEN);
}

/// The other side: our own front end must still work. Without this test,
/// a middleware that blocked EVERYTHING would pass all the tests above.
#[tokio::test]
async fn same_origin_requests_are_allowed() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;
    let body = json!({ "email": email, "password": PASSWORD });

    let modern = send_with_headers(
        &app,
        "POST",
        "/api/auth/login",
        Some(body.clone()),
        &[("sec-fetch-site", "same-origin")],
    )
    .await;
    let legacy = send_with_headers(
        &app,
        "POST",
        "/api/auth/login",
        Some(body),
        &[("origin", "https://stackaly.be"), ("host", "stackaly.be")],
    )
    .await;

    assert_eq!(modern.status(), StatusCode::NO_CONTENT);
    assert_eq!(legacy.status(), StatusCode::NO_CONTENT);
}

/// GET requests are never blocked: they must not change anything, so
/// there's nothing to forge. (It's also why no GET route may ever modify data.)
#[tokio::test]
async fn cross_site_get_is_not_blocked() {
    let app = app().await;

    let response =
        send_with_headers(&app, "GET", "/api/health", None, &[("sec-fetch-site", "cross-site")])
            .await;

    assert_eq!(response.status(), StatusCode::OK);
}

// ════════════════════════════════════════════════════════════════════
// 8. MAXIMUM PASSWORD LENGTH
// ════════════════════════════════════════════════════════════════════

#[tokio::test]
async fn password_longer_than_128_chars_is_rejected_at_registration() {
    let app = app().await;

    let mut body = register_body(&unique_email(), &unique_vat());
    body["password"] = json!("a".repeat(129));
    let response = send(&app, "POST", "/api/auth/register", Some(body), None).await;

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(response).await["field"], "password");
}

/// The limit itself is allowed: 128 characters, counted as characters.
/// "é" is 2 bytes, so this is 256 bytes but 128 characters.
#[tokio::test]
async fn password_of_exactly_128_chars_is_accepted() {
    let app = app().await;
    let email = unique_email();
    let password = "é".repeat(128);

    let mut body = register_body(&email, &unique_vat());
    body["password"] = json!(password);
    let response = send(&app, "POST", "/api/auth/register", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);

    assert_eq!(login_status(&app, &email, &password).await, StatusCode::NO_CONTENT);
}

/// At login, a too-long password is refused like any wrong password, but
/// before hashing and without touching the account (no lockout counter).
#[tokio::test]
async fn too_long_password_at_login_is_a_plain_wrong_password() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;
    let wrong_password = body_json(login(&app, &email, "wrong-password").await).await;

    let response = login(&app, &email, &"a".repeat(10_000)).await;

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(body_json(response).await, wrong_password, "same answer as a wrong password");
    // 1 from the "wrong-password" above, nothing from the 10 000 chars
    assert_eq!(user_by_email(&app, &email).await.unwrap().failed_login_count, 1);
}

// ════════════════════════════════════════════════════════════════════
// 9. THROTTLING PER IP
// ════════════════════════════════════════════════════════════════════
// The account lockout protects ONE account. These limits protect against
// one IP trying MANY accounts (credential stuffing) or spamming sign-ups.

/// Logs in with the request coming from a chosen client address.
/// A ConnectInfo set on the request wins over the MockConnectInfo of app().
async fn login_from(app: &TestApp, client: &str, email: &str, password: &str) -> Response {
    let mut request = Request::builder()
        .method("POST")
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json!({ "email": email, "password": password }).to_string()))
        .unwrap();
    request.extensions_mut().insert(ConnectInfo(client.parse::<SocketAddr>().unwrap()));

    app.router.clone().oneshot(request).await.unwrap()
}

/// Credential stuffing: one wrong password on each of many accounts.
/// No account reaches 5 failures, so only the per-IP limit can stop it.
#[tokio::test]
async fn too_many_failed_logins_from_one_ip_are_throttled() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..LOGIN_FAILURES_PER_IP {
        let status = login_status(&app, &unique_email(), "123456").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    // Now even the RIGHT password for a real account is refused from this IP...
    let response = login(&app, &email, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    // ...with how long to wait, in seconds (at most the 15-minute window)
    let retry_after: u64 =
        response.headers()[header::RETRY_AFTER].to_str().unwrap().parse().unwrap();
    assert!((1..=LOGIN_WINDOW.as_secs()).contains(&retry_after));
    assert_eq!(body_json(response).await["code"], "too_many_requests");

    // ...and the account itself was not touched: the 429 came BEFORE the service
    assert_eq!(user_by_email(&app, &email).await.unwrap().failed_login_count, 0);
}

/// The limit is per IP: the real user, somewhere else, can still log in.
#[tokio::test]
async fn throttling_one_ip_does_not_block_others() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..LOGIN_FAILURES_PER_IP {
        login_from(&app, "203.0.113.66:1234", &unique_email(), "123456").await;
    }
    let attacker = login_from(&app, "203.0.113.66:1234", &email, PASSWORD).await;
    let real_user = login_from(&app, "198.51.100.7:4321", &email, PASSWORD).await;

    assert_eq!(attacker.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(real_user.status(), StatusCode::NO_CONTENT);
}

/// Only FAILURES count: a shop where all the staff log in from the same
/// IP all day must never be throttled.
#[tokio::test]
async fn successful_logins_are_not_throttled() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..LOGIN_FAILURES_PER_IP + 5 {
        assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::NO_CONTENT);
    }
}

/// Sign-ups are limited per IP too, successful or not.
#[tokio::test]
async fn too_many_registrations_from_one_ip_are_throttled() {
    let app = app().await;

    for _ in 0..REGISTRATIONS_PER_IP {
        register_owner(&app).await; // asserts 201 inside
    }

    let response = send(
        &app,
        "POST",
        "/api/auth/register",
        Some(register_body(&unique_email(), &unique_vat())),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(response.headers().contains_key(header::RETRY_AFTER));
}
