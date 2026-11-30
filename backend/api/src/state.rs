use std::sync::Arc;

use sea_orm::DatabaseConnection;

use crate::rate_limit::{
    LOGIN_FAILURES_PER_IP, LOGIN_WINDOW, REGISTER_WINDOW, REGISTRATIONS_PER_IP, RateLimiter,
};

#[derive(Clone)]
pub struct AppState {
    pub db: DatabaseConnection,
    /// true when the API runs behind a reverse proxy that sets
    /// X-Forwarded-For (see client_ip.rs). Never true when exposed directly.
    pub trust_proxy: bool,
    // Arc: AppState is cloned for every request, and all clones must share
    // the SAME counters. Cloning an Arc copies a pointer, not the map.
    pub login_limiter: Arc<RateLimiter>,
    pub register_limiter: Arc<RateLimiter>,
}

impl AppState {
    /// A state with the production rate limits. Each call creates NEW
    /// (empty) limiters: every integration test gets its own counters.
    pub fn new(db: DatabaseConnection, trust_proxy: bool) -> Self {
        Self {
            db,
            trust_proxy,
            login_limiter: Arc::new(RateLimiter::new("login", LOGIN_FAILURES_PER_IP, LOGIN_WINDOW)),
            register_limiter: Arc::new(RateLimiter::new(
                "register",
                REGISTRATIONS_PER_IP,
                REGISTER_WINDOW,
            )),
        }
    }
}
