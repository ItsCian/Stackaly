//! Application error type: every handler returns `Result<_, AppError>`,
//! and every error is sent to the client in the same JSON format:
//! `{ "code": "...", "message": "..." }`, plus `"field": "..."` when the
//! error is about one input field (so a form can show it under that field).

use axum::{
    Json,
    extract::rejection::{JsonRejection, PathRejection},
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use sea_orm::{DbErr, SqlErr};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    /// The requested resource does not exist.
    #[error("Resource not found")]
    NotFound,

    /// No valid session: missing cookie, unknown token or expired session.
    #[error("Authentication required")]
    Unauthorized,

    /// Login failed. Same message for an unknown email and a wrong password,
    /// so the response never reveals which accounts exist.
    #[error("Invalid email or password")]
    InvalidCredentials,

    /// The user is authenticated but not allowed to do this
    /// (e.g. disabled account, missing role).
    #[error("{0}")]
    Forbidden(String),

    /// A business rule was not respected (e.g. invalid VAT number format).
    /// `field`: the input field at fault, if there is one (e.g. "vat_number").
    #[error("{message}")]
    Validation { message: String, field: Option<&'static str> },

    /// The request conflicts with existing data (e.g. duplicate VAT number).
    /// `field`: the input field at fault, if there is one (e.g. "email").
    #[error("{message}")]
    Conflict { message: String, field: Option<&'static str> },

    /// Axum rejected the request before the handler ran (malformed JSON,
    /// invalid path parameter). Axum's status code (400, 415, 422) is kept.
    #[error("{message}")]
    InvalidRequest { status: StatusCode, message: String },

    /// Rate limit reached (rate_limit.rs). The client may retry after
    /// `retry_after_secs`, sent in the standard `Retry-After` header.
    #[error("Too many attempts. Please try again later")]
    TooManyRequests { retry_after_secs: u64 },

    /// Unexpected server-side failure. The detail is logged, never sent.
    #[error("Internal server error")]
    Internal(String),
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code) = match &self {
            AppError::NotFound => (StatusCode::NOT_FOUND, "not_found"),

            AppError::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized"),

            AppError::InvalidCredentials => (StatusCode::UNAUTHORIZED, "invalid_credentials"),

            AppError::Forbidden(_) => (StatusCode::FORBIDDEN, "forbidden"),

            AppError::Validation { .. } => (StatusCode::BAD_REQUEST, "validation_error"),

            AppError::Conflict { .. } => (StatusCode::CONFLICT, "conflict"),

            // `status` is borrowed here; StatusCode is Copy, so `*` is free.
            AppError::InvalidRequest { status, .. } => (*status, "invalid_request"),

            AppError::TooManyRequests { .. } => {
                (StatusCode::TOO_MANY_REQUESTS, "too_many_requests")
            }

            AppError::Internal(detail) => {
                tracing::error!(detail = %detail, "internal server error");

                (StatusCode::INTERNAL_SERVER_ERROR, "internal_error")
            }
        };

        let mut body = json!({
            "code": code,
            "message": self.to_string(),
        });

        // Only these two variants carry a field; add it to the JSON when set
        if let AppError::Validation { field: Some(field), .. }
        | AppError::Conflict { field: Some(field), .. } = &self
        {
            body["field"] = json!(field);
        }

        let mut response = (status, Json(body)).into_response();

        // Retry-After (RFC 9110): seconds to wait. A header, not a JSON field,
        // so any HTTP client (browser, curl, proxy) understands it.
        if let AppError::TooManyRequests { retry_after_secs } = self {
            response.headers_mut().insert(header::RETRY_AFTER, retry_after_secs.into());
        }

        response
    }
}

// Short constructors, so call sites stay one line:
//   AppError::validation("Invalid email")                -> no field
//   AppError::validation("Invalid email").on("email")    -> field "email"
impl AppError {
    pub fn validation(message: impl Into<String>) -> Self {
        AppError::Validation { message: message.into(), field: None }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        AppError::Conflict { message: message.into(), field: None }
    }

    /// Attaches the input field at fault. Does nothing on other variants.
    pub fn on(mut self, name: &'static str) -> Self {
        if let AppError::Validation { field, .. } | AppError::Conflict { field, .. } = &mut self {
            *field = Some(name);
        }
        self
    }
}

/// Database errors, so `?` works on SeaORM calls.
impl From<DbErr> for AppError {
    fn from(err: DbErr) -> Self {
        match err.sql_err() {
            // Safety net: a unique violation not handled by a service gives 409, not 500.
            Some(SqlErr::UniqueConstraintViolation(_)) => {
                AppError::conflict("This resource already exists")
            }
            _ => AppError::Internal(err.to_string()),
        }
    }
}

/// Invalid JSON body (used by the `AppJson` extractor).
impl From<JsonRejection> for AppError {
    fn from(rejection: JsonRejection) -> Self {
        AppError::InvalidRequest { status: rejection.status(), message: rejection.body_text() }
    }
}

/// Invalid path parameter (used by the `AppPath` extractor).
impl From<PathRejection> for AppError {
    fn from(rejection: PathRejection) -> Self {
        AppError::InvalidRequest { status: rejection.status(), message: rejection.body_text() }
    }
}
