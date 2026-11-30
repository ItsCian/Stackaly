use std::net::SocketAddr;

use api::config::Config;
use api::state::AppState;

use tracing_subscriber::EnvFilter;
#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();

    let config = Config::from_env().expect("invalid configuration");

    tracing_subscriber::fmt().with_env_filter(EnvFilter::from_default_env()).init();

    let db = sea_orm::Database::connect(&config.database_url)
        .await
        .expect("Failed to connect to database");

    std::sync::LazyLock::force(&api::auth::password::DUMMY_HASH);

    let state = AppState::new(db, config.trust_proxy);

    let listener = tokio::net::TcpListener::bind(format!("{}:{}", config.host, config.port))
        .await
        .expect("Failed to bind TCP listener");

    tracing::info!(
        "Server listening on {}",
        listener.local_addr().expect("Failed to get local address")
    );

    let app = api::build_app(state);

    // with_connect_info: makes the client's TCP address available to the
    // `client_ip` middleware (rate limiting and logs). Without it, every
    // request fails with a 500 (see client_ip.rs).
    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
        .await
        .expect("Server failed");
}
