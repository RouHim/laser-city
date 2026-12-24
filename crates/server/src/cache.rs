//! In-memory cache with TTL for upstream responses (JSON bodies).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct CacheEntry {
    value: String,
    inserted: Instant,
}

/// A simple thread-safe TTL cache keyed by strings.
///
/// Time is injected by the caller (`now`) so tests stay deterministic.
pub struct TtlCache {
    entries: Mutex<HashMap<String, CacheEntry>>,
    ttl: Duration,
}

impl TtlCache {
    pub fn new(ttl: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            ttl,
        }
    }

    /// Returns the cached value when present and not expired.
    pub fn get(&self, key: &str, now: Instant) -> Option<String> {
        let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let entry = entries.get(key)?;
        if now.saturating_duration_since(entry.inserted) < self.ttl {
            Some(entry.value.clone())
        } else {
            None
        }
    }

    /// Stores a value under `key`, replacing any previous entry.
    pub fn insert(&self, key: String, value: String, now: Instant) {
        let mut entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        entries.insert(
            key,
            CacheEntry {
                value,
                inserted: now,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn given_empty_cache_when_getting_then_returns_none() {
        let cache = TtlCache::new(Duration::from_secs(60));

        assert_eq!(cache.get("key", Instant::now()), None);
    }

    #[test]
    fn given_inserted_entry_when_getting_within_ttl_then_returns_value() {
        let cache = TtlCache::new(Duration::from_secs(60));
        let now = Instant::now();
        cache.insert("key".to_string(), "value".to_string(), now);

        assert_eq!(
            cache.get("key", now + Duration::from_secs(30)),
            Some("value".to_string())
        );
    }

    #[test]
    fn given_inserted_entry_when_getting_after_ttl_then_returns_none() {
        let cache = TtlCache::new(Duration::from_secs(60));
        let now = Instant::now();
        cache.insert("key".to_string(), "value".to_string(), now);

        assert_eq!(cache.get("key", now + Duration::from_secs(61)), None);
    }

    #[test]
    fn given_existing_key_when_inserting_again_then_value_is_overwritten() {
        let cache = TtlCache::new(Duration::from_secs(60));
        let now = Instant::now();
        cache.insert("key".to_string(), "old".to_string(), now);
        cache.insert("key".to_string(), "new".to_string(), now);

        assert_eq!(cache.get("key", now), Some("new".to_string()));
    }
}
