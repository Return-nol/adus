use crate::cache::{normalize_key, Cache};
use crate::store::Store;

/// Looks up a key the same way `Cache::insert` stores it.
pub fn lookup(cache: &Cache, key: &str) -> Option<String> {
    let key = normalize_key(key);
    cache.fetch(&key)
}

/// Formats a report line; nothing in this crate calls it.
pub fn render_report(name: &str, value: &str) -> String {
    format!("{name}: {value}")
}
