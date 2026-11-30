//! Katalog plugin yang dikenal Adus.

/// Plugin yang dikenal Adus. Enum tertutup: menambah plugin berarti menambah varian di sini.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluginId {
    Codegraph,
}

impl PluginId {
    pub const ALL: [PluginId; 1] = [PluginId::Codegraph];

    /// Id stabil yang dipakai di API, DB, dan path data.
    pub fn as_str(self) -> &'static str {
        match self {
            PluginId::Codegraph => "codegraph",
        }
    }

    pub fn parse(raw: &str) -> Option<PluginId> {
        PluginId::ALL.into_iter().find(|id| id.as_str() == raw)
    }

    pub fn name(self) -> &'static str {
        match self {
            PluginId::Codegraph => "codegraph",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            PluginId::Codegraph => {
                "Symbol and caller search for review agents; downloads ~65 MB from GitHub on first enable and uses ~300 MB on disk (set ADUS_CODEGRAPH_BIN for offline installs)."
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_round_trips_every_plugin_id() {
        for id in PluginId::ALL {
            assert_eq!(PluginId::parse(id.as_str()), Some(id));
        }
    }

    #[test]
    fn parse_rejects_unknown_id() {
        assert_eq!(PluginId::parse("nope"), None);
    }
}
