//! Status siklus hidup sebuah plugin.

#[derive(Debug, Clone, PartialEq)]
pub enum PluginStatus {
    NotInstalled,
    Installing,
    Ready { version: String },
    Failed { reason: String },
}

impl PluginStatus {
    /// Nama status stabil untuk API dan UI.
    pub fn kind(&self) -> &'static str {
        match self {
            PluginStatus::NotInstalled => "not_installed",
            PluginStatus::Installing => "installing",
            PluginStatus::Ready { .. } => "ready",
            PluginStatus::Failed { .. } => "failed",
        }
    }
}
