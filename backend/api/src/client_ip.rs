//! Finds the client's IP address once per request, for rate limiting and logs.
//!
//! The middleware puts the IP in two places:
//! - the request extensions, so a handler can read it with `Extension<ClientIp>`;
//! - a tracing span, so EVERY log line written during this request
//!   automatically shows `request{ip=...}`, without passing the IP around.

use std::net::{IpAddr, SocketAddr};

use axum::{
    extract::{ConnectInfo, Request, State},
    http::HeaderMap,
    middleware::Next,
    response::Response,
};
use tracing::Instrument;

use crate::state::AppState;

/// The client's IP address, as resolved by the `client_ip` middleware.
#[derive(Clone, Copy, Debug)]
pub struct ClientIp(pub IpAddr);

/// Middleware: resolves the IP, stores it, and runs the request inside a span.
///
/// `ConnectInfo` is the TCP peer address. Axum only provides it when the
/// server is started with `into_make_service_with_connect_info` (main.rs).
/// If it's missing, this extractor fails with a 500: on purpose, so a
/// misconfigured server is noticed instead of silently not rate limiting.
pub async fn client_ip(
    State(state): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    mut request: Request,
    next: Next,
) -> Response {
    let ip = resolve(peer.ip(), request.headers(), state.trust_proxy);
    request.extensions_mut().insert(ClientIp(ip));

    let span = tracing::info_span!("request", ip = %ip);
    next.run(request).instrument(span).await
}

/// The client's IP: the TCP peer, or, behind a trusted reverse proxy,
/// the address the proxy saw.
///
/// Why the RIGHTMOST X-Forwarded-For entry? Each proxy APPENDS the address
/// it received the request from. The client can send its own fake header:
///   client sends:        X-Forwarded-For: 6.6.6.6        (a lie)
///   our proxy appends:   X-Forwarded-For: 6.6.6.6, 81.2.3.4
/// Only the last entry was written by OUR proxy, so it's the only one to trust.
/// Taking the first one would let an attacker pick any IP, and so get a
/// fresh rate-limit quota on every request.
///
/// `trust_proxy` must be false when the API is exposed directly: then the
/// header comes straight from the client and can't be trusted at all.
fn resolve(peer: IpAddr, headers: &HeaderMap, trust_proxy: bool) -> IpAddr {
    if !trust_proxy {
        return peer;
    }

    headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|value| value.to_str().ok())
        // A request can carry several X-Forwarded-For lines: the last line's
        // last entry is the one our proxy added
        .flat_map(|line| line.split(','))
        .last()
        .and_then(|entry| entry.trim().parse().ok())
        // No (valid) header: talk to whoever is connected
        .unwrap_or(peer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    const PEER: &str = "10.0.0.1"; // e.g. the reverse proxy itself

    fn resolve_with(xff: &[&'static str], trust_proxy: bool) -> String {
        let mut headers = HeaderMap::new();
        for value in xff {
            headers.append("x-forwarded-for", HeaderValue::from_static(value));
        }
        resolve(PEER.parse().unwrap(), &headers, trust_proxy).to_string()
    }

    #[test]
    fn without_proxy_the_header_is_ignored() {
        // Exposed directly: anyone can send this header, so it means nothing
        assert_eq!(resolve_with(&["6.6.6.6"], false), PEER);
    }

    #[test]
    fn behind_a_proxy_the_rightmost_entry_wins() {
        // The client's fake 6.6.6.6 is on the left; our proxy's entry on the right
        assert_eq!(resolve_with(&["6.6.6.6, 81.2.3.4"], true), "81.2.3.4");
    }

    #[test]
    fn several_header_lines_are_read_in_order() {
        assert_eq!(resolve_with(&["6.6.6.6", "81.2.3.4"], true), "81.2.3.4");
    }

    #[test]
    fn missing_or_garbage_header_falls_back_to_the_peer() {
        assert_eq!(resolve_with(&[], true), PEER);
        assert_eq!(resolve_with(&["not-an-ip"], true), PEER);
    }
}
