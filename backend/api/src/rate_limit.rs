//! In-memory rate limiting per client IP (fixed window).
//!
//! The account lockout (5 wrong passwords → 15 min) protects ONE account.
//! It does nothing against credential stuffing: an attacker trying one
//! password on 1000 different accounts never hits it. This limiter counts
//! per IP instead, across all accounts.
//!
//! Why hand-written and not a crate (tower_governor)? It's ~100 lines,
//! has no extra dependency, and fits the "only count FAILED logins" rule,
//! which generic middleware crates don't do (they count every request).
//!
//! Limits of this design (accepted for the MVP, see the STA-6 review):
//! - in memory: counters reset when the API restarts, and are not shared
//!   if one day several API instances run behind a load balancer;
//! - fixed window: up to 2× the limit in a short burst across a window
//!   boundary (19 at 14:59, 20 more at 15:00). A sliding window fixes
//!   that, at the cost of more code. Good enough against brute force.

use std::{
    collections::HashMap,
    net::IpAddr,
    sync::Mutex,
    time::{Duration, Instant},
};

use crate::errors::AppError;

/// Failed logins allowed per IP per window. Higher than the account
/// lockout (5): someone mistyping their own password locks their account
/// first; only an attacker spraying many accounts reaches this.
/// Also generous because all the staff of one shop share one IP.
pub const LOGIN_FAILURES_PER_IP: u32 = 20;
pub const LOGIN_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Sign-ups allowed per IP per window (successful or not).
pub const REGISTRATIONS_PER_IP: u32 = 10;
pub const REGISTER_WINDOW: Duration = Duration::from_secs(60 * 60);

/// One IP's counter for the current window.
struct Window {
    started: Instant,
    count: u32,
}

pub struct RateLimiter {
    /// Shown in the logs ("login", "register"), to know which limit fired.
    name: &'static str,
    max: u32,
    window: Duration,
    // std Mutex, not tokio's: it's never held across an .await (every
    // method below locks, does a few HashMap operations, and unlocks).
    // A std Mutex is faster for that; tokio's is for locks held while awaiting.
    state: Mutex<State>,
}

struct State {
    windows: HashMap<IpAddr, Window>,
    last_cleanup: Instant,
}

impl RateLimiter {
    pub fn new(name: &'static str, max: u32, window: Duration) -> Self {
        Self {
            name,
            max,
            window,
            state: Mutex::new(State { windows: HashMap::new(), last_cleanup: Instant::now() }),
        }
    }

    /// Fails with TooManyRequests if this IP has used up its quota.
    /// Does NOT count anything: call `record` for that.
    pub fn check(&self, ip: IpAddr) -> Result<(), AppError> {
        self.check_at(ip, Instant::now())
    }

    /// Counts one hit (a failed login, a sign-up) for this IP.
    pub fn record(&self, ip: IpAddr) {
        self.record_at(ip, Instant::now());
    }

    // The `_at` versions take the current time as a parameter, so the unit
    // tests below can "jump" 15 minutes ahead without sleeping.

    fn check_at(&self, ip: IpAddr, now: Instant) -> Result<(), AppError> {
        let state = self.state.lock().unwrap(); // poisoned only if a holder panicked
        let Some(window) = state.windows.get(&key(ip)) else {
            return Ok(()); // never seen: fine
        };

        let elapsed = now.duration_since(window.started);
        if elapsed >= self.window || window.count < self.max {
            return Ok(()); // window over, or quota left
        }

        // Rounded UP, so the client never retries one second too early.
        let retry_after = (self.window - elapsed).as_secs() + 1;
        tracing::warn!(
            target: "security",
            limiter = self.name,
            retry_after_secs = retry_after,
            "rate limit reached"
        );
        Err(AppError::TooManyRequests { retry_after_secs: retry_after })
    }

    fn record_at(&self, ip: IpAddr, now: Instant) {
        let mut state = self.state.lock().unwrap();
        state.cleanup(now, self.window);

        // entry(): one lookup to "get it, or insert a new one"
        let window = state.windows.entry(key(ip)).or_insert(Window { started: now, count: 0 });

        // Expired window: start a fresh one instead of adding to the old count
        if now.duration_since(window.started) >= self.window {
            *window = Window { started: now, count: 0 };
        }
        window.count += 1;
    }
}

impl State {
    /// Forgets expired windows, at most once per window length. Without
    /// this, the map would grow forever (every IP ever seen stays in it).
    /// "At most once per window" keeps it cheap even under attack.
    fn cleanup(&mut self, now: Instant, window: Duration) {
        if now.duration_since(self.last_cleanup) < window {
            return;
        }
        self.windows.retain(|_, w| now.duration_since(w.started) < window);
        self.last_cleanup = now;
    }
}

/// The value actually counted for an IP.
///
/// IPv6: an internet provider gives each customer a whole /64 block,
/// that's 2^64 addresses. Counting per address would let an attacker
/// switch address on every request, so we count per /64 block.
///
/// IPv4-mapped IPv6 (`::ffff:1.2.3.4`): what a dual-stack socket reports
/// for an IPv4 client. Turned back into the IPv4 address, so the same
/// client is never counted under two keys.
fn key(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            // Keep the first 64 bits, zero the last 64
            None => IpAddr::V6((u128::from(v6) & !((1u128 << 64) - 1)).into()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: Duration = Duration::from_secs(60);

    fn limiter() -> RateLimiter {
        RateLimiter::new("test", 3, WINDOW)
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn allows_up_to_the_limit_then_blocks() {
        let limiter = limiter();
        let now = Instant::now();

        for _ in 0..3 {
            assert!(limiter.check_at(ip("1.2.3.4"), now).is_ok());
            limiter.record_at(ip("1.2.3.4"), now);
        }

        assert!(limiter.check_at(ip("1.2.3.4"), now).is_err());
    }

    #[test]
    fn other_ips_are_not_affected() {
        let limiter = limiter();
        let now = Instant::now();
        for _ in 0..3 {
            limiter.record_at(ip("1.2.3.4"), now);
        }

        assert!(limiter.check_at(ip("5.6.7.8"), now).is_ok());
    }

    #[test]
    fn unblocks_when_the_window_is_over() {
        let limiter = limiter();
        let start = Instant::now();
        for _ in 0..3 {
            limiter.record_at(ip("1.2.3.4"), start);
        }

        assert!(limiter.check_at(ip("1.2.3.4"), start + WINDOW).is_ok());
        // And the count restarts from zero, not from 3
        limiter.record_at(ip("1.2.3.4"), start + WINDOW);
        assert!(limiter.check_at(ip("1.2.3.4"), start + WINDOW).is_ok());
    }

    #[test]
    fn retry_after_is_the_time_left_rounded_up() {
        let limiter = limiter();
        let start = Instant::now();
        for _ in 0..3 {
            limiter.record_at(ip("1.2.3.4"), start);
        }

        let err = limiter.check_at(ip("1.2.3.4"), start + Duration::from_millis(20_500));
        assert!(matches!(err, Err(AppError::TooManyRequests { retry_after_secs: 40 })));
    }

    #[test]
    fn ipv6_is_counted_per_64_block() {
        let limiter = limiter();
        let now = Instant::now();
        // Same /64, different last 64 bits: the same "client"
        for host in ["2001:db8:1:2::1", "2001:db8:1:2::2", "2001:db8:1:2:ffff::9"] {
            limiter.record_at(ip(host), now);
        }

        assert!(limiter.check_at(ip("2001:db8:1:2::abcd"), now).is_err());
        assert!(limiter.check_at(ip("2001:db8:1:3::1"), now).is_ok(), "other /64");
    }

    #[test]
    fn ipv4_mapped_ipv6_counts_as_ipv4() {
        assert_eq!(key(ip("::ffff:1.2.3.4")), ip("1.2.3.4"));
    }

    #[test]
    fn cleanup_forgets_expired_windows() {
        let limiter = limiter();
        let start = Instant::now();
        limiter.record_at(ip("1.2.3.4"), start);

        // A record one window later triggers the cleanup
        limiter.record_at(ip("5.6.7.8"), start + WINDOW);

        let state = limiter.state.lock().unwrap();
        assert_eq!(state.windows.len(), 1, "the expired 1.2.3.4 window should be gone");
    }
}
