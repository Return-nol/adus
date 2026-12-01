//! Backend indeks kode: codegraph sungguhan, atau (feature `test-support`) jawaban baku untuk test.
//! Enum, bukan `dyn Trait`, sesuai aturan seam proyek.

use std::path::Path;
use std::time::Duration;

#[cfg(feature = "test-support")]
use crate::codegraph::CallerHit;
use crate::codegraph::{CallersResult, CodegraphBin, RunError, SymbolHit};

#[derive(Debug, Clone)]
pub enum CodeIndexBackend {
    Codegraph(CodegraphBin),
    #[cfg(feature = "test-support")]
    Canned(Canned),
}

/// Jawaban baku: `query` mengembalikan `symbols` (dipotong ke `limit`, seperti codegraph),
/// `callers` mengembalikan `callers` dengan penanda `callers_truncated`, `index` menunggu `index_delay` lalu mengembalikan `index_result`.
#[cfg(feature = "test-support")]
#[derive(Debug, Clone)]
pub struct Canned {
    pub symbols: Vec<SymbolHit>,
    pub callers: Vec<CallerHit>,
    /// Penanda terpotong yang dilaporkan `callers`, seperti `truncated` milik codegraph.
    pub callers_truncated: bool,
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
            callers_truncated: false,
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
    ) -> Result<CallersResult, RunError> {
        match self {
            CodeIndexBackend::Codegraph(bin) => bin.callers(root, scratch, name).await,
            #[cfg(feature = "test-support")]
            CodeIndexBackend::Canned(canned) => Ok(CallersResult {
                hits: canned.callers.clone(),
                truncated: canned.callers_truncated,
            }),
        }
    }
}
