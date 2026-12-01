//! Parser output CLI codegraph (spec Appendix A.3/A.4). Field tak dikenal diabaikan.

use serde::Deserialize;

use super::runner::{RunError, clip};

/// Satu definisi simbol dari `codegraph query`. Path relatif terhadap root clone, dipisah `/`.
#[derive(Debug, Clone, PartialEq)]
pub struct SymbolHit {
    pub name: String,
    pub qualified_name: String,
    pub kind: String,
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
    pub signature: Option<String>,
}

/// Satu pemanggil dari `codegraph callers`; `lines` adalah baris pemanggilan (1-based).
#[derive(Debug, Clone, PartialEq)]
pub struct CallerHit {
    pub name: String,
    pub kind: String,
    pub path: String,
    pub start_line: u32,
    pub lines: Vec<u32>,
}

/// Hasil `codegraph callers`: pemanggil nyata, dan apakah codegraph memotong daftarnya.
/// Baris `imports` dan `interface-impl` ikut dihitung batas codegraph tetapi dibuang di sini,
/// jadi jumlah `hits` tidak menunjukkan apakah daftarnya terpotong; `truncated` yang menunjukkan.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CallersResult {
    pub hits: Vec<CallerHit>,
    pub truncated: bool,
}

/// Batas panjang pesan error parser, supaya potongan output tak ikut bocor panjang.
const MAX_PARSE_ERROR_CHARS: usize = 120;

fn parse_err(err: &serde_json::Error) -> RunError {
    RunError::Parse(clip(&err.to_string(), MAX_PARSE_ERROR_CHARS))
}

#[derive(Deserialize)]
struct QueryItem {
    node: Node,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    name: String,
    qualified_name: Option<String>,
    kind: String,
    file_path: String,
    start_line: u32,
    end_line: u32,
    signature: Option<String>,
}

/// `query --json`: urutan codegraph dipertahankan; node `file`/`import` dibuang.
pub(super) fn parse_query(stdout: &str) -> Result<Vec<SymbolHit>, RunError> {
    let items: Vec<QueryItem> = serde_json::from_str(stdout).map_err(|e| parse_err(&e))?;
    Ok(items
        .into_iter()
        .map(|item| item.node)
        .filter(|node| node.kind != "file" && node.kind != "import")
        .map(|node| SymbolHit {
            qualified_name: node.qualified_name.unwrap_or_else(|| node.name.clone()),
            name: node.name,
            kind: node.kind,
            path: node.file_path,
            start_line: node.start_line,
            end_line: node.end_line,
            signature: node.signature,
        })
        .collect())
}

#[derive(Deserialize)]
struct CallersOut {
    #[serde(default)]
    definitions: Vec<DefinitionGroup>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct DefinitionGroup {
    #[serde(default)]
    callers: Vec<CallerRow>,
    #[serde(default)]
    edges: Vec<Edge>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CallerRow {
    id: Option<String>,
    name: String,
    kind: String,
    file_path: String,
    start_line: u32,
}

#[derive(Deserialize)]
struct Edge {
    source: String,
    kind: String,
    line: Option<u32>,
    metadata: Option<EdgeMetadata>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EdgeMetadata {
    synthesized_by: Option<String>,
}

impl Edge {
    /// Panggilan nyata: kind `calls` dan bukan tautan deklarasi ke implementasi interface.
    /// Jenis `synthesizedBy` lain (callback, event, fn pointer) adalah panggilan tak langsung yang sah.
    fn is_real_call(&self) -> bool {
        self.kind == "calls"
            && self
                .metadata
                .as_ref()
                .and_then(|m| m.synthesized_by.as_deref())
                != Some(INTERFACE_IMPL)
    }
}

const INTERFACE_IMPL: &str = "interface-impl";

/// `callers --json`. Stdout yang tak diawali `{` berarti simbol tak dikenal (teks biasa, exit 0).
/// Dibaca dari `definitions[]` (baris punya `id`) dan `edges`; baris tanpa edge panggilan nyata
/// (hanya `imports`, atau deklarasi trait) dibuang, `lines` diambil dari edge yang lolos.
/// `truncated` bernilai true bila level atas atau salah satu grup definisi melaporkannya.
pub(super) fn parse_callers(stdout: &str) -> Result<CallersResult, RunError> {
    let text = stdout.trim_start();
    if !text.starts_with('{') {
        return Ok(CallersResult::default());
    }
    let out: CallersOut = serde_json::from_str(text).map_err(|e| parse_err(&e))?;
    let truncated = out.truncated || out.definitions.iter().any(|g| g.truncated);

    let mut hits: Vec<(String, CallerHit)> = Vec::new();
    for group in out.definitions {
        for row in group.callers {
            let Some(id) = row.id else { continue };
            let mut lines: Vec<u32> = Vec::new();
            let mut has_call = false;
            for edge in group
                .edges
                .iter()
                .filter(|e| e.source == id && e.is_real_call())
            {
                has_call = true;
                lines.extend(edge.line);
            }
            if !has_call {
                continue;
            }
            match hits.iter_mut().find(|(seen, _)| *seen == id) {
                Some((_, hit)) => hit.lines.extend(lines),
                None => hits.push((
                    id,
                    CallerHit {
                        name: row.name,
                        kind: row.kind,
                        path: row.file_path,
                        start_line: row.start_line,
                        lines,
                    },
                )),
            }
        }
    }
    let hits = hits
        .into_iter()
        .map(|(_, mut hit)| {
            hit.lines.sort_unstable();
            hit.lines.dedup();
            hit
        })
        .collect();
    Ok(CallersResult { hits, truncated })
}

#[derive(Deserialize)]
struct Status {
    #[serde(default)]
    initialized: bool,
    index: Option<StatusIndex>,
}

#[derive(Deserialize)]
struct StatusIndex {
    state: Option<String>,
}

/// `status --json`: sukses hanya bila `initialized == true` dan `index.state == "complete"`.
pub(super) fn check_status(stdout: &str) -> Result<(), RunError> {
    let status: Status = serde_json::from_str(stdout).map_err(|e| parse_err(&e))?;
    let failed = |reason: String| RunError::Failed {
        code: None,
        stderr_excerpt: reason,
    };
    if !status.initialized {
        return Err(failed("index was not initialized".to_string()));
    }
    match status.index.and_then(|i| i.state).as_deref() {
        Some("complete") => Ok(()),
        Some(state) => Err(failed(format!(
            "index is not complete (state: {})",
            clip(state, 32)
        ))),
        None => Err(failed("index state is unknown".to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUERY_EXACT: &str = include_str!("../../tests/fixtures/codegraph/query_exact.json");
    const QUERY_FUZZY: &str = include_str!("../../tests/fixtures/codegraph/query_fuzzy.json");
    const CALLERS: &str = include_str!("../../tests/fixtures/codegraph/callers.json");
    const CALLERS_NONE: &str = include_str!("../../tests/fixtures/codegraph/callers_none.json");
    const CALLERS_NOT_FOUND: &str =
        include_str!("../../tests/fixtures/codegraph/callers_not_found.txt");
    const CALLERS_TRAIT: &str = include_str!("../../tests/fixtures/codegraph/callers_trait.json");
    const STATUS_COMPLETE: &str =
        include_str!("../../tests/fixtures/codegraph/status_complete.json");

    #[test]
    fn parses_query_fixture() {
        let hits = parse_query(QUERY_EXACT).expect("parse");
        assert_eq!(
            hits,
            vec![SymbolHit {
                name: "Cache".into(),
                qualified_name: "Cache".into(),
                kind: "struct".into(),
                path: "src/cache.rs".into(),
                start_line: 4,
                end_line: 6,
                signature: None,
            }]
        );
    }

    #[test]
    fn query_drops_file_and_import_kinds_and_keeps_order() {
        let all: serde_json::Value = serde_json::from_str(QUERY_FUZZY).expect("fixture");
        let kinds: Vec<&str> = all
            .as_array()
            .expect("array")
            .iter()
            .filter_map(|item| item["node"]["kind"].as_str())
            .collect();
        assert!(kinds.contains(&"file") && kinds.contains(&"import"));

        let hits = parse_query(QUERY_FUZZY).expect("parse");
        assert!(!hits.is_empty());
        assert!(hits.iter().all(|h| h.kind != "file" && h.kind != "import"));
        let kept: Vec<&str> = kinds
            .iter()
            .copied()
            .filter(|k| *k != "file" && *k != "import")
            .collect();
        let got: Vec<&str> = hits.iter().map(|h| h.kind.as_str()).collect();
        assert_eq!(got, kept);
    }

    #[test]
    fn query_keeps_signature_of_methods() {
        let hits = parse_query(QUERY_FUZZY).expect("parse");
        assert!(
            hits.iter()
                .any(|h| h.qualified_name == "Cache::new" && h.signature.is_some())
        );
    }

    #[test]
    fn parses_empty_query() {
        assert_eq!(parse_query("[]\n").expect("parse"), vec![]);
    }

    #[test]
    fn parses_callers_fixture() {
        let result = parse_callers(CALLERS).expect("parse");
        assert!(!result.truncated);
        let hits = result.hits;
        let got: Vec<(&str, &str, u32, &[u32])> = hits
            .iter()
            .map(|h| {
                (
                    h.name.as_str(),
                    h.path.as_str(),
                    h.start_line,
                    h.lines.as_slice(),
                )
            })
            .collect();
        assert_eq!(
            got,
            vec![
                ("lookup", "src/report.rs", 5, &[6][..]),
                ("insert", "src/cache.rs", 15, &[16][..]),
            ]
        );
    }

    #[test]
    fn parses_empty_callers() {
        assert_eq!(
            parse_callers(CALLERS_NONE).expect("parse"),
            CallersResult::default()
        );
    }

    #[test]
    fn callers_not_found_is_empty() {
        assert_eq!(
            parse_callers(CALLERS_NOT_FOUND).expect("parse"),
            CallersResult::default()
        );
    }

    #[test]
    fn callers_drop_interface_impl_declaration_but_keep_real_caller() {
        let hits = parse_callers(CALLERS_TRAIT).expect("parse").hits;
        let names: Vec<(&str, &str)> = hits
            .iter()
            .map(|h| (h.name.as_str(), h.path.as_str()))
            .collect();
        assert_eq!(names, vec![("lookup", "src/report.rs")]);
        assert_eq!(hits[0].lines, vec![7]);
    }

    #[test]
    fn callers_keep_other_synthesized_edges_and_merge_definitions() {
        let json = r#"{
          "definitions": [
            {"callers": [
               {"id":"a","name":"a","kind":"function","filePath":"x.rs","startLine":1,"relationships":["calls"],"lines":[3]},
               {"id":"b","name":"b","kind":"function","filePath":"y.rs","startLine":2,"relationships":["calls"],"lines":[9]}],
             "edges": [
               {"source":"a","kind":"calls","line":8,"metadata":{"resolvedBy":"x"}},
               {"source":"a","kind":"calls","line":3,"metadata":{"synthesizedBy":"callback","via":"v"}},
               {"source":"b","kind":"calls","line":9,"metadata":{"synthesizedBy":"interface-impl"}}]},
            {"callers": [
               {"id":"a","name":"a","kind":"function","filePath":"x.rs","startLine":1,"relationships":["calls"],"lines":[3]}],
             "edges": [
               {"source":"a","kind":"calls","line":3},
               {"source":"a","kind":"imports","line":1}]}
          ]}"#;
        let hits = parse_callers(json).expect("parse").hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "a");
        assert_eq!(hits[0].lines, vec![3, 8]);
    }

    #[test]
    fn callers_truncated_is_read_from_the_top_level_or_any_group() {
        // The cut list can hold fewer kept rows than the limit: `imports` rows count toward it.
        for (json, expected) in [
            (r#"{"definitions":[],"truncated":true}"#, true),
            (
                r#"{"definitions":[{"truncated":false},{"truncated":true}],"truncated":false}"#,
                true,
            ),
            (
                r#"{"definitions":[{"truncated":false}],"truncated":false}"#,
                false,
            ),
            (r#"{"definitions":[]}"#, false),
        ] {
            assert_eq!(
                parse_callers(json).expect("parse").truncated,
                expected,
                "{json}"
            );
        }
    }

    #[test]
    fn rejects_malformed_json() {
        assert!(matches!(parse_query("[{"), Err(RunError::Parse(_))));
        assert!(matches!(
            parse_callers("{\"definitions\": 3}"),
            Err(RunError::Parse(_))
        ));
        assert!(matches!(check_status("not json"), Err(RunError::Parse(_))));
    }

    #[test]
    fn parses_status_complete() {
        check_status(STATUS_COMPLETE).expect("complete index");
    }

    #[test]
    fn status_incomplete_is_error() {
        for json in [
            r#"{"initialized":true,"index":{"state":"partial"}}"#,
            r#"{"initialized":true,"index":{"state":null}}"#,
            r#"{"initialized":true}"#,
            r#"{"initialized":false,"index":{"state":"complete"}}"#,
        ] {
            assert!(
                matches!(check_status(json), Err(RunError::Failed { code: None, .. })),
                "{json}"
            );
        }
    }
}
