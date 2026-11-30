//! Backend indeks kode: codegraph sungguhan, atau (feature `test-support`) jawaban baku untuk test.
//! Enum, bukan `dyn Trait`, sesuai aturan seam proyek.

use std::path::Path;
use std::time::Duration;

use crate::codegraph::{CallerHit, CodegraphBin, RunError, SymbolHit};

#[derive(Debug, Clone)]
pub enum CodeIndexBackend {
    Codegraph(CodegraphBin),
    #[cfg(feature = "test-support")]
    Canned(Canned),
}

/// Jawaban baku: `query` mengembalikan `symbols` (dipotong ke `limit`, seperti codegraph),
/// `callers` mengembalikan `callers`, `index` menunggu `index_delay` lalu mengembalikan `index_result`.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone)]
pub struct Canned {
    pub symbols: Vec<SymbolHit>,
    pub callers: Vec<CallerHit>,
    pub index_delay: Duration,
    /// `Err(alasan)` menjadi `RunError::Failed` dengan alasan itu.
    pub index_result: Result<(), String>,
}

#[cfg(feature = "test-support")]
impl Default for Canned {
    fn default() -> Self {
        Canned {
            symbols: Vec::new(),
            callers: Vec::new(),
            index_delay: Duration::ZERO,
            index_result: Ok(()),
        }
    }
}

impl CodeIndexBackend {
    /// Versi yang dilaporkan backend (status `Ready`).
    pub fn version(&self) -> String {
        match self {
            CodeIndexBackend::Codegraph(bin) => bin.version.clone(),
            #[cfg(feature = "test-support")]
            CodeIndexBackend::Canned(_) => "canned".to_string(),
        }
    }

    pub async fn index(
        &self,
        root: &Path,
        scratch: &Path,
        timeout: Duration,
    ) -> Result<(), RunError> {
        match self {
            CodeIndexBackend::Codegraph(bin) => bin.index(root, scratch, timeout).await,
            #[cfg(feature = "test-support")]
            CodeIndexBackend::Canned(canned) => {
                tokio::time::sleep(canned.index_delay).await;
                canned
                    .index_result
                    .clone()
                    .map_err(|reason| RunError::Failed {
                        code: None,
                        stderr_excerpt: reason,
                    })
            }
        }
    }

    pub async fn query(
        &self,
        root: &Path,
        scratch: &Path,
        name: &str,
        limit: usize,
    ) -> Result<Vec<SymbolHit>, RunError> {
        match self {
            CodeIndexBackend::Codegraph(bin) => bin.query(root, scratch, name, limit).await,
            #[cfg(feature = "test-support")]
            CodeIndexBackend::Canned(canned) => {
                Ok(canned.symbols.iter().take(limit).cloned().collect())
            }
        }
    }

    pub async fn callers(
        &self,
        root: &Path,
        scratch: &Path,
        name: &str,
    ) -> Result<Vec<CallerHit>, RunError> {
        match self {
            CodeIndexBackend::Codegraph(bin) => bin.callers(root, scratch, name).await,
            #[cfg(feature = "test-support")]
            CodeIndexBackend::Canned(canned) => Ok(canned.callers.clone()),
        }
    }
}

#[cfg(all(test, feature = "test-support"))]
mod tests {
    use super::*;

    fn hit(name: &str) -> SymbolHit {
        SymbolHit {
            name: name.into(),
            qualified_name: name.into(),
            kind: "function".into(),
            path: "src/a.rs".into(),
            start_line: 1,
            end_line: 2,
            signature: None,
        }
    }

    #[tokio::test]
    async fn canned_answers_come_back_and_query_honours_limit() {
        let backend = CodeIndexBackend::Canned(Canned {
            symbols: vec![hit("a"), hit("b"), hit("c")],
            callers: vec![CallerHit {
                name: "x".into(),
                kind: "function".into(),
                path: "src/x.rs".into(),
                start_line: 3,
                lines: vec![4],
            }],
            ..Canned::default()
        });
        let root = Path::new("/r");
        let found = backend.query(root, root, "a", 2).await.expect("query");
        assert_eq!(found, vec![hit("a"), hit("b")]);
        let callers = backend.callers(root, root, "a").await.expect("callers");
        assert_eq!(callers.len(), 1);
        backend
            .index(root, root, Duration::from_secs(1))
            .await
            .expect("index");
    }

    #[tokio::test]
    async fn canned_index_failure_becomes_run_error() {
        let backend = CodeIndexBackend::Canned(Canned {
            index_result: Err("boom".into()),
            ..Canned::default()
        });
        let root = Path::new("/r");
        let err = backend
            .index(root, root, Duration::from_secs(1))
            .await
            .expect_err("fails");
        assert!(matches!(
            err,
            RunError::Failed { code: None, ref stderr_excerpt } if stderr_excerpt == "boom"
        ));
    }
}
