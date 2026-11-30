use crate::store::Store;

/// An in-memory key/value cache.
pub struct Cache {
    entries: Vec<(String, String)>,
}

impl Cache {
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    pub fn insert(&mut self, key: &str, value: &str) {
        self.entries.push((normalize_key(key), value.to_string()));
    }
}

impl Store for Cache {
    fn fetch(&self, key: &str) -> Option<String> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.clone())
    }
}

/// Trims and lower-cases a key so lookups are case-insensitive.
pub fn normalize_key(key: &str) -> String {
    key.trim().to_lowercase()
}
