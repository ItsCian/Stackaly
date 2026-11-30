//! Integration tests for registration (US-01) and login security (US-02),
//! against a real Postgres (db-test).
//! Run with `just test`: it starts db-test and applies migrations first.
//!
//! Every test uses a fresh email and VAT number, so tests can run in
//! parallel and the test database never needs to be emptied.

mod common;

use api::entities::{memberships, sessions};
use axum::http::{StatusCode, header};
use chrono::{Duration, Utc};
use common::*;
use sea_orm::{ActiveModelTrait, ColumnTrait, EntityTrait, IntoActiveModel, QueryFilter, Set};
use serde_json::json;

// ── Happy path ──────────────────────────────────────────────────────

/// AC 3: after signing up, the owner is logged in, inside their new company.
#[tokio::test]
async fn register_logs_in_as_owner() {
    let app = app().await;
    let email = unique_email();

    let response =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &unique_vat())), None)
            .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let cookie = session_cookie(&response);

    // The cookie alone is enough to be recognized
    let me = send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await;
    assert_eq!(me.status(), StatusCode::OK);
    let me = body_json(me).await;
    assert_eq!(me["role"], "owner");
    assert!(me["company_id"].is_string(), "the new company must be the active one");

    // And the DB has exactly what we expect: one owner membership, added by nobody
    let user = user_by_email(&app, &email).await.expect("user was not created");
    let membership = memberships::Entity::find()
        .filter(memberships::Column::UserId.eq(user.id))
        .one(&app.db)
        .await
        .unwrap()
        .expect("membership was not created");
    assert_eq!(membership.role, "owner");
    assert_eq!(membership.added_by, None);
    assert_eq!(membership.company_id.to_string(), me["company_id"].as_str().unwrap());
}

/// The session cookie has the same security flags as the login one.
#[tokio::test]
async fn register_sets_a_secure_cookie() {
    let app = app().await;

    let response = send(
        &app,
        "POST",
        "/api/auth/register",
        Some(register_body(&unique_email(), &unique_vat())),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let set_cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    assert!(set_cookie.starts_with("session="));
    assert!(set_cookie.contains("HttpOnly"));
    assert!(set_cookie.contains("Secure"));
    assert!(set_cookie.contains("SameSite=Strict"));
}

/// Email and VAT number are stored in their normalized form,
/// whatever way the user typed them.
#[tokio::test]
async fn register_normalizes_email_and_vat() {
    let app = app().await;
    let email = unique_email();
    let vat = unique_vat(); // e.g. "BE0812345603"

    // "  OWNER-...@EXAMPLE.COM " and "be 0812.345.603"
    let messy_email = format!("  {}  ", email.to_uppercase());
    let messy_vat = format!("be {}.{}.{}", &vat[2..6], &vat[6..9], &vat[9..]);

    let response = send(
        &app,
        "POST",
        "/api/auth/register",
        Some(register_body(&messy_email, &messy_vat)),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    assert!(user_by_email(&app, &email).await.is_some(), "email was not normalized");
    assert!(company_by_vat(&app, &vat).await.is_some(), "VAT number was not normalized");
}

/// The password chosen at sign-up works for logging in later.
#[tokio::test]
async fn register_then_login_with_same_credentials() {
    let app = app().await;
    let email = unique_email();

    let response =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &unique_vat())), None)
            .await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let login = send(
        &app,
        "POST",
        "/api/auth/login",
        Some(json!({ "email": email, "password": PASSWORD })),
        None,
    )
    .await;
    assert_eq!(login.status(), StatusCode::NO_CONTENT);
}

// ── Conflicts (AC 2: email already in use) ──────────────────────────

/// The important one: proves the transaction is all-or-nothing.
/// The company is inserted BEFORE the user, so when the user insert fails
/// on the duplicate email, the company must be rolled back with it.
#[tokio::test]
async fn duplicate_email_is_rejected_and_rolled_back() {
    let app = app().await;
    let email = unique_email();

    let first =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &unique_vat())), None)
            .await;
    assert_eq!(first.status(), StatusCode::CREATED);

    // Same email, but a NEW valid VAT number: the company insert succeeds,
    // then the user insert fails.
    let second_vat = unique_vat();
    let second =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &second_vat)), None)
            .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);
    let body = body_json(second).await;
    assert_eq!(body["message"], "This email address is already in use");

    // No orphan company left behind
    assert!(
        company_by_vat(&app, &second_vat).await.is_none(),
        "the company of the failed sign-up was not rolled back"
    );
}

/// A VAT number already used by another company is refused,
/// and no user is created for the failed sign-up.
#[tokio::test]
async fn duplicate_vat_is_rejected() {
    let app = app().await;
    let vat = unique_vat();

    let first =
        send(&app, "POST", "/api/auth/register", Some(register_body(&unique_email(), &vat)), None)
            .await;
    assert_eq!(first.status(), StatusCode::CREATED);

    let second_email = unique_email();
    let second =
        send(&app, "POST", "/api/auth/register", Some(register_body(&second_email, &vat)), None)
            .await;
    assert_eq!(second.status(), StatusCode::CONFLICT);

    assert!(user_by_email(&app, &second_email).await.is_none());
}

// ── Validation (AC 2: invalid VAT number format) ────────────────────

#[tokio::test]
async fn invalid_vat_is_rejected() {
    let app = app().await;
    let email = unique_email();

    // Valid format, wrong checksum (BE0403219991 is the valid one)
    let response =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, "BE0403219990")), None)
            .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(response).await["code"], "validation_error");

    assert!(user_by_email(&app, &email).await.is_none());
}

#[tokio::test]
async fn short_password_is_rejected() {
    let app = app().await;
    let email = unique_email();
    let mut body = register_body(&email, &unique_vat());
    body["password"] = json!("short");

    let response = send(&app, "POST", "/api/auth/register", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(response).await["code"], "validation_error");

    assert!(user_by_email(&app, &email).await.is_none());
}

/// Characters, not bytes: 5 accented letters are 10 bytes but only 5 characters.
#[tokio::test]
async fn password_length_counts_characters_not_bytes() {
    let app = app().await;
    let mut body = register_body(&unique_email(), &unique_vat());
    body["password"] = json!("ééééé");

    let response = send(&app, "POST", "/api/auth/register", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn invalid_email_is_rejected() {
    let app = app().await;

    let response = send(
        &app,
        "POST",
        "/api/auth/register",
        Some(register_body("not-an-email", &unique_vat())),
        None,
    )
    .await;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    assert_eq!(body_json(response).await["code"], "validation_error");
}

/// A missing field is rejected by the JSON extractor, before the service runs.
#[tokio::test]
async fn missing_company_is_rejected() {
    let app = app().await;
    let mut body = register_body(&unique_email(), &unique_vat());
    body.as_object_mut().unwrap().remove("company");

    let response = send(&app, "POST", "/api/auth/register", Some(body), None).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body_json(response).await["code"], "invalid_request");
}

// ── Login security (US-02.2 / STA-4) ────────────────────────────────

/// Moves this user's session `last_seen_at` into the past, to fake idle time.
async fn set_last_seen(app: &TestApp, email: &str, ago: Duration) {
    let mut session = only_session(app, email).await.into_active_model();
    session.last_seen_at = Set((Utc::now() - ago).into());
    session.update(&app.db).await.unwrap();
}

/// AC 1: after five wrong passwords, even the RIGHT password is refused.
#[tokio::test]
async fn five_failures_lock_the_account() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..5 {
        assert_eq!(login_status(&app, &email, "wrong-password").await, StatusCode::UNAUTHORIZED);
    }

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::UNAUTHORIZED);
    assert!(user_by_email(&app, &email).await.unwrap().locked_until.is_some());
}

/// "Consecutive": a successful login in between resets the counter.
#[tokio::test]
async fn success_resets_the_failure_counter() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    for _ in 0..4 {
        login_status(&app, &email, "wrong-password").await;
    }
    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::NO_CONTENT);
    for _ in 0..4 {
        login_status(&app, &email, "wrong-password").await;
    }

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::NO_CONTENT);
}

/// "Temporarily": once locked_until is in the past, the right password works again.
#[tokio::test]
async fn expired_lock_allows_login() {
    let app = app().await;
    let (email, _) = register_owner(&app).await;

    let mut user = user_by_email(&app, &email).await.unwrap().into_active_model();
    user.locked_until = Set(Some((Utc::now() - Duration::minutes(1)).into()));
    user.update(&app.db).await.unwrap();

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::NO_CONTENT);
    assert!(user_by_email(&app, &email).await.unwrap().locked_until.is_none());
}

/// AC 2: a session left idle too long is refused, and removed.
#[tokio::test]
async fn idle_session_is_rejected() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;
    let session_id = only_session(&app, &email).await.id;

    set_last_seen(&app, &email, Duration::hours(1)).await;

    let response = send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(sessions::Entity::find_by_id(session_id).one(&app.db).await.unwrap().is_none());
}

/// An active user is NOT logged out: each request pushes last_seen_at forward.
#[tokio::test]
async fn activity_refreshes_last_seen() {
    let app = app().await;
    let (email, cookie) = register_owner(&app).await;

    set_last_seen(&app, &email, Duration::minutes(5)).await;

    let response = send(&app, "GET", "/api/auth/me", None, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::OK);

    let last_seen = only_session(&app, &email).await.last_seen_at.with_timezone(&Utc);
    assert!(Utc::now() - last_seen < Duration::minutes(1), "last_seen_at was not refreshed");
}

/// AC 3 (US-09): users of a suspended company can't log in.
#[tokio::test]
async fn suspended_company_blocks_login() {
    let app = app().await;
    let email = unique_email();
    let vat = unique_vat();
    let response =
        send(&app, "POST", "/api/auth/register", Some(register_body(&email, &vat)), None).await;
    assert_eq!(response.status(), StatusCode::CREATED);

    let mut company = company_by_vat(&app, &vat).await.unwrap().into_active_model();
    company.suspended_at = Set(Some(Utc::now().into()));
    company.update(&app.db).await.unwrap();

    assert_eq!(login_status(&app, &email, PASSWORD).await, StatusCode::FORBIDDEN);
}
