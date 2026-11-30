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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_names_every_status() {
        let kinds = [
            PluginStatus::NotInstalled.kind(),
            PluginStatus::Installing.kind(),
            PluginStatus::Ready {
                version: "1".into(),
            }
            .kind(),
            PluginStatus::Failed { reason: "x".into() }.kind(),
        ];
        assert_eq!(kinds, ["not_installed", "installing", "ready", "failed"]);
    }
}
