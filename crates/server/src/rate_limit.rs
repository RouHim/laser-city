//! Rate limiter for upstream APIs (e.g. Nominatim: max. 1 request/s
//! per application).

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A minimal interval rate limiter. Time is injected by the caller
/// (`now`) so tests stay deterministic. Denied requests are not recorded.
pub struct RateLimiter {
    min_interval: Duration,
    last: Mutex<Option<Instant>>,
}

impl RateLimiter {
    pub fn new(min_interval: Duration) -> Self {
        Self {
            min_interval,
            last: Mutex::new(None),
        }
    }

    /// Returns true when the request is allowed; allowed requests are recorded.
    pub fn check_and_record(&self, now: Instant) -> bool {
        let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(previous) = *last
            && now.saturating_duration_since(previous) < self.min_interval
        {
            return false;
        }
        *last = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn given_fresh_limiter_when_checking_then_first_request_is_allowed() {
        let limiter = RateLimiter::new(Duration::from_secs(1));

        assert!(limiter.check_and_record(Instant::now()));
    }

    #[test]
    fn given_recent_request_when_checking_within_interval_then_request_is_denied() {
        let limiter = RateLimiter::new(Duration::from_secs(1));
        let now = Instant::now();
        assert!(limiter.check_and_record(now));

        assert!(!limiter.check_and_record(now + Duration::from_millis(500)));
    }

    #[test]
    fn given_recent_request_when_checking_after_interval_then_request_is_allowed() {
        let limiter = RateLimiter::new(Duration::from_secs(1));
        let now = Instant::now();
        assert!(limiter.check_and_record(now));

        assert!(limiter.check_and_record(now + Duration::from_secs(1)));
    }
}
