//! HTTP layer for authentication: extract, call the service, set the cookie.

use axum::{Extension, Json, extract::State, http::StatusCode};
use axum_extra::extract::{
    CookieJar,
    cookie::{Cookie, SameSite},
};
use time::Duration;

use super::dto::{LoginRequest, MeResponse, RegisterRequest};
use super::service::{self, AuthUser, NewSession, SESSION_DURATION_HOURS};
use crate::client_ip::ClientIp;
use crate::errors::AppError;
use crate::extract::AppJson;
use crate::state::AppState;

/// Name of the session cookie, shared by login, logout and the auth extractor.
pub const SESSION_COOKIE: &str = "session";

/// POST /auth/login
///
/// On success, responds 204 No Content with the session cookie.
/// The token is only ever sent in the cookie, never in the response body.
///
/// Rate limited per IP: after LOGIN_FAILURES_PER_IP failed logins, every
/// attempt from that IP gets 429 until the window ends (rate_limit.rs).
pub async fn login(
    State(state): State<AppState>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    jar: CookieJar,
    AppJson(input): AppJson<LoginRequest>, // body extractor: always LAST
) -> Result<(CookieJar, StatusCode), AppError> {
    // BEFORE the service: a blocked IP never reaches Argon2, so flooding
    // the login can't eat the server's CPU either.
    state.login_limiter.check(ip)?;

    match service::login(&state.db, input).await {
        Ok(session) => Ok((jar.add(session_cookie(session)), StatusCode::NO_CONTENT)),
        Err(err) => {
            // Only wrong credentials count. Not a disabled account (the
            // password was right) and not a DB error (not the client's fault).
            if matches!(err, AppError::InvalidCredentials) {
                state.login_limiter.record(ip);
            }
            Err(err)
        }
    }
}

/// POST /auth/register (US-01)
///
/// Creates the company, its owner and logs the owner in.
/// On success, responds 201 Created with the session cookie, no body:
/// the front end then calls GET /auth/me to get the company id.
///
/// Rate limited per IP: every attempt counts, successful or not, so one
/// IP can't create hundreds of companies (spam, VAT number squatting).
pub async fn register(
    State(state): State<AppState>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    jar: CookieJar,
    AppJson(input): AppJson<RegisterRequest>,
) -> Result<(CookieJar, StatusCode), AppError> {
    state.register_limiter.check(ip)?;
    state.register_limiter.record(ip);

    let session = service::register(&state.db, input).await?;

    Ok((jar.add(session_cookie(session)), StatusCode::CREATED))
}

/// Builds the session cookie. Shared by login and register so both
/// always set exactly the same security flags.
fn session_cookie(session: NewSession) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, session.token))
        .http_only(true) // JavaScript can't read it (XSS can't steal it)
        .secure(true) // HTTPS only (browsers allow http://localhost)
        .same_site(SameSite::Strict) // never sent on cross-site requests
        .path("/")
        .max_age(Duration::hours(SESSION_DURATION_HOURS)) // same lifetime as the session
        .build()
}

/// POST /auth/logout
///
/// Always responds 204 No Content, even without a valid session
/// (logging out twice is not an error).
pub async fn logout(
    State(state): State<AppState>,
    jar: CookieJar,
) -> Result<(CookieJar, StatusCode), AppError> {
    if let Some(cookie) = jar.get(SESSION_COOKIE) {
        service::logout(&state.db, cookie.value()).await?;
    }

    let jar = jar.remove(Cookie::build(SESSION_COOKIE).path("/"));

    Ok((jar, StatusCode::NO_CONTENT))
}

/// GET /auth/me
///
/// Returns the authenticated caller. No `Result`: if there is no valid
/// session, the `AuthUser` extractor rejects the request before this runs.
pub async fn me(auth: AuthUser) -> Json<MeResponse> {
    let (company_id, role) = match auth.company {
        Some(company) => (Some(company.id), Some(company.role)),
        None => (None, None),
    };

    Json(MeResponse { user_id: auth.user_id, company_id, role })
}
