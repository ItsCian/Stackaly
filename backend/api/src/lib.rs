pub mod auth;
pub mod client_ip;
pub mod config;
pub mod csrf;
pub mod entities;
pub mod errors;
pub mod extract;
pub mod platform;
pub mod rate_limit;
pub mod state;

use axum::{Json, Router, extract::State, routing::get};
use serde_json::{Value, json};

use crate::errors::AppError;
use crate::state::AppState;

async fn health(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    state.db.ping().await?;

    Ok(Json(json!({
        "status": "ok",
        "database": "ok"
    })))
}

async fn not_found() -> AppError {
    AppError::NotFound
}

pub fn build_app(state: AppState) -> Router {
    // from_fn_with_state: the middleware needs `trust_proxy` from the state
    let client_ip = axum::middleware::from_fn_with_state(state.clone(), client_ip::client_ip);

    // All API routes, written without the /api prefix
    let api = Router::new()
        .route("/health", get(health))
        .merge(platform::router())
        .nest("/auth", auth::router())
        // Unknown URL under /api → JSON NotFound error
        .fallback(not_found)
        .layer(axum::middleware::from_fn(csrf::csrf))
        // Layers run outside-in: the LAST one added runs FIRST. client_ip
        // is added after csrf so it runs before it, and a blocked CSRF
        // request is logged with its IP too.
        .layer(client_ip);

    Router::new()
        // Prefixes every route in `api`: /health → /api/health,
        // /companies → /api/companies
        .nest("/api", api)
        // Gives the state to every route, nested ones included
        .with_state(state)
}
