/// Read access to stored values.
pub trait Store {
    /// Returns the value stored under `key`, if any.
    fn fetch(&self, key: &str) -> Option<String>;
}
