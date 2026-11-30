use std::env;

pub struct Config {
    pub database_url: String,
    pub host: String,
    pub port: u16,
    /// TRUST_PROXY=true only behind a reverse proxy that sets X-Forwarded-For.
    pub trust_proxy: bool,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        Ok(Self {
            database_url: required("DATABASE_URL")?,
            host: env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
            port: env::var("PORT")
                .unwrap_or_else(|_| "3000".to_string())
                .parse::<u16>()
                .map_err(|e| format!("PORT must be a number between 0 and 65535: {e}"))?,
            // Off unless explicitly "true": trusting the header by mistake
            // would let anyone choose their IP (see client_ip.rs)
            trust_proxy: env::var("TRUST_PROXY").is_ok_and(|v| v == "true"),
        })
    }
}

fn required(name: &str) -> Result<String, String> {
    env::var(name).map_err(|_| format!("missing required environment variable: {name}"))
}
