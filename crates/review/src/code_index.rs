//! The per-review code index (codegraph, see `adus-plugins`) and the text of the `find_symbol` and
//! `find_callers` tools built on it.
//!
//! The index is built in the background right after the clone, so a review that never calls the
//! tools pays only for the process. A failed or timed out index is logged and becomes
//! [`IndexState::Unavailable`]; it never fails the review. Everything the index names is
//! re-validated against the clone before it is shown: a path outside the clone, a secret file,
//! `.git` or `.codegraph` is dropped.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use adus_plugins::backend::CodeIndexBackend;
use adus_plugins::codegraph::{CallerHit, CallersResult, RunError, SymbolHit};
use tempfile::TempDir;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::tools::{Capped, GREP_MAX_LINE_CHARS, NOTE_RESERVE_CHARS, excerpt, read_text};
use crate::workspace::{RepoWorkspace, is_secret_path};

/// How long a tool call waits for an index that is still being built.
pub(crate) const INDEX_WAIT: Duration = Duration::from_secs(30);
/// `find_symbol` asks the index for more than it shows: the index cuts its ranking before
/// the exact matches are moved to the front.
pub(crate) const SYMBOL_FETCH_LIMIT: usize = 30;
const MAX_DEFINITIONS: usize = 10;
const MAX_EXCERPT_LINES: usize = 40;
/// The index lists 20 callers by default and the runner passes no other limit.
const MAX_CALLERS: usize = 20;
/// Longest name or kind printed from an index result, like [`MAX_SIGNATURE_CHARS`].
const MAX_NAME_CHARS: usize = 200;
const MAX_CALL_LINES: usize = 5;
const MAX_CHARS: usize = 8_000;
/// Longest signature printed on a definition row.
const MAX_SIGNATURE_CHARS: usize = 200;

pub(crate) const NOT_READY_TEXT: &str =
    "The code index is still being built; use grep or find_files for now.";
pub(crate) const UNAVAILABLE_TEXT: &str =
    "The code index is unavailable for this review; use grep.";
pub(crate) const QUERY_FAILED_TEXT: &str = "The code index could not answer this query; use grep.";

/// Where the background index build stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum IndexState {
    Indexing,
    Ready,
    /// The build failed or timed out. The reason is for logs, never for the model.
    Unavailable(String),
}

/// The code index of one review: the backend, the clone it indexed and the scratch directory its
/// child processes use as `HOME`. Dropping it stops a build that is still running and removes the
/// scratch directory.
#[derive(Debug)]
pub(crate) struct CodeIndex {
    backend: CodeIndexBackend,
    root: PathBuf,
    scratch_path: PathBuf,
    scratch: Option<TempDir>,
    state: watch::Receiver<IndexState>,
    task: Option<JoinHandle<()>>,
    wait: Duration,
}

impl CodeIndex {
    /// [`Self::start_with`] with the default wait of [`INDEX_WAIT`].
    pub(crate) async fn start(
        backend: CodeIndexBackend,
        workspace: Arc<RepoWorkspace>,
        timeout: Duration,
    ) -> Arc<Self> {
        Self::start_with(backend, workspace, timeout, INDEX_WAIT).await
    }

    /// Starts indexing `workspace` in the background. `timeout` caps the build; a tool call waits
    /// at most `wait` for it. The scratch directory is made in the system temp dir, never in the
    /// clone: codegraph refuses to index a parent of its `HOME`.
    pub(crate) async fn start_with(
        backend: CodeIndexBackend,
        workspace: Arc<RepoWorkspace>,
        timeout: Duration,
        wait: Duration,
    ) -> Arc<Self> {
        let root = workspace.root().to_path_buf();
        let scratch = tokio::task::spawn_blocking(TempDir::new).await;
        let (tx, state) = watch::channel(IndexState::Indexing);
        let (scratch, scratch_path, task) = match scratch {
            Ok(Ok(dir)) => {
                let path = dir.path().to_path_buf();
                let task = tokio::spawn(run_index(
                    backend.clone(),
                    Arc::clone(&workspace),
                    path.clone(),
                    timeout,
                    tx,
                ));
                (Some(dir), path, Some(task))
            }
            Ok(Err(err)) => {
                tracing::debug!(error = %err, "code index unavailable: no scratch directory");
                tx.send_replace(IndexState::Unavailable(format!(
                    "cannot create the scratch directory: {err}"
                )));
                (None, PathBuf::new(), None)
            }
            Err(join) => {
                tracing::debug!(error = %join, "code index unavailable: scratch task failed");
                tx.send_replace(IndexState::Unavailable("scratch task failed".to_owned()));
                (None, PathBuf::new(), None)
            }
        };
        Arc::new(Self {
            backend,
            root,
            scratch_path,
            scratch,
            state,
            task,
            wait,
        })
    }

    /// The current state, without waiting.
    #[cfg(test)]
    pub(crate) fn state(&self) -> IndexState {
        let current = self.state.borrow().clone();
        // The build task ended without reporting (it panicked): nothing will ever change this.
        if current == IndexState::Indexing && self.state.has_changed().is_err() {
            return IndexState::Unavailable("the index task stopped".to_owned());
        }
        current
    }

    /// Waits up to the configured `wait` for the build to finish. Still [`IndexState::Indexing`]
    /// when the wait ran out.
    pub(crate) async fn wait_ready(&self) -> IndexState {
        let mut rx = self.state.clone();
        match tokio::time::timeout(self.wait, rx.wait_for(|s| *s != IndexState::Indexing)).await {
            Ok(Ok(state)) => state.clone(),
            Ok(Err(_)) => IndexState::Unavailable("the index task stopped".to_owned()),
            Err(_) => IndexState::Indexing,
        }
    }

    pub(crate) async fn symbols(
        &self,
        name: &str,
        limit: usize,
    ) -> Result<Vec<SymbolHit>, RunError> {
        self.backend
            .query(&self.root, &self.scratch_path, name, limit)
            .await
    }

    pub(crate) async fn callers(&self, name: &str) -> Result<CallersResult, RunError> {
        self.backend
            .callers(&self.root, &self.scratch_path, name)
            .await
    }
}

impl Drop for CodeIndex {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
        // Removing the directory is filesystem work: keep it off the async runtime when there is one.
        if let Some(scratch) = self.scratch.take() {
            match tokio::runtime::Handle::try_current() {
                Ok(handle) => {
                    drop(handle.spawn_blocking(move || drop(scratch)));
                }
                Err(_) => drop(scratch),
            }
        }
    }
}

/// `workspace` is held for the whole build so the clone outlives the index process: the task is
/// aborted when the [`CodeIndex`] drops, which drops the running command (it kills its child)
/// before this parameter, and only then can the last reference to the clone go.
async fn run_index(
    backend: CodeIndexBackend,
    workspace: Arc<RepoWorkspace>,
    scratch: PathBuf,
    timeout: Duration,
    tx: watch::Sender<IndexState>,
) {
    let built =
        tokio::time::timeout(timeout, backend.index(workspace.root(), &scratch, timeout)).await;
    let state = match built {
        Ok(Ok(())) => IndexState::Ready,
        Ok(Err(err)) => {
            tracing::debug!(error = %err, "code index unavailable: build failed");
            IndexState::Unavailable(err.to_string())
        }
        Err(_) => {
            tracing::debug!("code index unavailable: build timed out");
            IndexState::Unavailable("the index build timed out".to_owned())
        }
    };
    tx.send_replace(state);
}

/// Arguments of a `find_symbol` call after normalization.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct SymbolQuery {
    pub name: String,
    pub kind: Option<String>,
    pub path: Option<String>,
}

/// A file of the clone as the tools see it: its normalized path and, when it is a readable text
/// file, its lines.
struct Source {
    rel: String,
    lines: Option<Vec<String>>,
}

/// Validates and reads the files the index names. A path that is not an existing file of the
/// clone, or that is hidden or secret, has no [`Source`], so the hit that names it is dropped.
struct Sources<'a> {
    ws: &'a RepoWorkspace,
    files: HashMap<String, Option<Source>>,
}

impl<'a> Sources<'a> {
    fn new(ws: &'a RepoWorkspace) -> Self {
        Self {
            ws,
            files: HashMap::new(),
        }
    }

    fn get(&mut self, path: &str) -> Option<&Source> {
        let ws = self.ws;
        self.files
            .entry(path.to_owned())
            .or_insert_with(|| load(ws, path))
            .as_ref()
    }
}

fn load(ws: &RepoWorkspace, path: &str) -> Option<Source> {
    let resolved = ws.resolve_existing_file(path).ok()?;
    if is_secret_path(resolved.rel()) {
        return None;
    }
    let lines = read_text(resolved.abs())
        .ok()
        .map(|text| text.lines().map(str::to_owned).collect());
    Some(Source {
        rel: resolved.rel().to_owned(),
        lines,
    })
}

/// True when `rel` is `prefix` itself or inside the directory `prefix`.
fn is_under(rel: &str, prefix: &str) -> bool {
    rel == prefix
        || rel
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// A hit is exact when the query is its simple or its qualified name.
fn is_exact(hit: &SymbolHit, name: &str) -> bool {
    hit.name == name || hit.qualified_name == name
}

fn one_line(text: &str, max: usize) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    excerpt(&joined, max)
}

/// The text of a `find_symbol` call: matching definitions, exact-name matches first, each with a
/// numbered source excerpt read from the clone. Blocking (reads files).
pub(crate) fn render_symbols(
    ws: &RepoWorkspace,
    query: &SymbolQuery,
    hits: Vec<SymbolHit>,
) -> String {
    let mut sources = Sources::new(ws);
    let mut found: Vec<(SymbolHit, String)> = Vec::new();
    for hit in hits {
        if query
            .kind
            .as_deref()
            .is_some_and(|kind| !hit.kind.eq_ignore_ascii_case(kind))
        {
            continue;
        }
        let Some(source) = sources.get(&hit.path) else {
            continue;
        };
        if query
            .path
            .as_deref()
            .is_some_and(|prefix| !is_under(&source.rel, prefix))
        {
            continue;
        }
        let rel = source.rel.clone();
        found.push((hit, rel));
    }
    // Stable: the index's own order survives inside each group.
    found.sort_by_key(|(hit, _)| !is_exact(hit, &query.name));

    let name = excerpt(&query.name, MAX_NAME_CHARS);
    if found.is_empty() {
        return format!(
            "No definitions of `{name}` found in the code index; use grep for text that is not a symbol name."
        );
    }
    let total = found.len();
    let mut out = Capped::new(MAX_CHARS - NOTE_RESERVE_CHARS);
    let noun = if total == 1 {
        "definition"
    } else {
        "definitions"
    };
    out.push_line(&format!("[find_symbol `{name}`: {total} {noun}]"));
    let mut shown = 0;
    let mut cut = false;
    for (hit, rel) in found.iter().take(MAX_DEFINITIONS) {
        if !push_definition(&mut out, &mut sources, hit, rel) {
            cut = true;
            break;
        }
        shown += 1;
    }
    let mut text = out.text;
    if cut || shown < total {
        text.push_str(&format!(
            "[... truncated: showing {shown} of {total} definitions; narrow with kind or path]\n"
        ));
    }
    text.pop();
    text
}

/// Appends one definition row and its excerpt. `false` when the character cap stopped it.
fn push_definition(out: &mut Capped, sources: &mut Sources, hit: &SymbolHit, rel: &str) -> bool {
    let lines = sources.get(&hit.path).and_then(|s| s.lines.as_deref());
    let start = hit.start_line.max(1) as usize;
    // The index's end line can sit one past the real end of the file.
    let end = match lines {
        Some(lines) => (hit.end_line as usize)
            .max(start)
            .min(lines.len().max(start)),
        None => (hit.end_line as usize).max(start),
    };
    let signature = hit
        .signature
        .as_deref()
        .map(|sig| one_line(sig, MAX_SIGNATURE_CHARS))
        .filter(|sig| !sig.is_empty())
        .map(|sig| format!(" {sig}"))
        .unwrap_or_default();
    let row = format!(
        "{rel}:{start}-{end} {} {}{signature}",
        one_line(&hit.kind, MAX_NAME_CHARS),
        one_line(&hit.qualified_name, MAX_NAME_CHARS)
    );
    if !out.push_line(&row) {
        return false;
    }
    let Some(lines) = lines else {
        return true;
    };
    if start > lines.len() {
        return true;
    }
    let last = end.min(start + MAX_EXCERPT_LINES - 1);
    for n in start..=last {
        let text = excerpt(&lines[n - 1], GREP_MAX_LINE_CHARS);
        if !out.push_line(&format!("{n}: {text}")) {
            return false;
        }
    }
    if last < end {
        let more = end - last;
        let note = format!(
            "[... truncated: {more} more lines; read_file {rel} from line {} for the rest]",
            last + 1
        );
        return out.push_line(&note);
    }
    true
}

/// The text of a `find_callers` call: the callers the index resolved, each with the call-site
/// lines read from the clone. Blocking (reads files).
pub(crate) fn render_callers(
    ws: &RepoWorkspace,
    name: &str,
    path: Option<&str>,
    callers: CallersResult,
) -> String {
    // The index counts rows Adus later drops (imports, interface links) toward its 20-row limit,
    // so only its own `truncated` flag says whether the list was cut.
    let capped = callers.truncated;
    let mut sources = Sources::new(ws);
    let mut found: Vec<(CallerHit, String)> = Vec::new();
    for hit in callers.hits {
        let Some(source) = sources.get(&hit.path) else {
            continue;
        };
        if path.is_some_and(|prefix| !is_under(&source.rel, prefix)) {
            continue;
        }
        let rel = source.rel.clone();
        found.push((hit, rel));
    }

    let name = excerpt(name, MAX_NAME_CHARS);
    if found.is_empty() {
        if capped {
            let scope = path.map_or_else(String::new, |p| format!(" under `{p}`"));
            return format!(
                "No callers of `{name}`{scope} among the first {MAX_CALLERS} callers the code index lists; others may exist. Use grep to confirm."
            );
        }
        return format!(
            "No callers of `{name}` found by the code index. It lists only direct calls it resolved, \
             so dynamic dispatch may be missed; use grep to confirm."
        );
    }
    let total = found.len();
    let mut out = Capped::new(MAX_CHARS - NOTE_RESERVE_CHARS);
    let noun = if total == 1 { "caller" } else { "callers" };
    out.push_line(&format!("[find_callers `{name}`: {total} {noun}]"));
    let mut shown = 0;
    let mut cut = false;
    for (hit, rel) in found.iter().take(MAX_CALLERS) {
        if !push_caller(&mut out, &mut sources, hit, rel) {
            cut = true;
            break;
        }
        shown += 1;
    }
    let mut text = out.text;
    if cut || shown < total {
        text.push_str(&format!(
            "[... truncated: showing {shown} of {total} callers; narrow with path]\n"
        ));
    }
    if capped {
        text.push_str(&if path.is_some() {
            format!(
                "[path filter applied to the index's first {MAX_CALLERS} callers; others may exist; use grep]\n"
            )
        } else {
            format!(
                "[the index lists at most {MAX_CALLERS} callers; more may exist; use grep to see all]\n"
            )
        });
    }
    text.pop();
    text
}

/// Appends one caller row and its call-site lines. `false` when the character cap stopped it.
fn push_caller(out: &mut Capped, sources: &mut Sources, hit: &CallerHit, rel: &str) -> bool {
    let row = format!(
        "{rel}:{} {} {}",
        hit.start_line,
        one_line(&hit.kind, MAX_NAME_CHARS),
        one_line(&hit.name, MAX_NAME_CHARS)
    );
    if !out.push_line(&row) {
        return false;
    }
    let mut call_lines = hit.lines.clone();
    call_lines.sort_unstable();
    call_lines.dedup();
    let lines = sources.get(&hit.path).and_then(|s| s.lines.as_deref());
    for &n in call_lines.iter().take(MAX_CALL_LINES) {
        let text = lines
            .and_then(|lines| lines.get((n as usize).checked_sub(1)?))
            .map_or_else(
                || "[line unavailable]".to_owned(),
                |line| excerpt(line.trim(), GREP_MAX_LINE_CHARS),
            );
        if !out.push_line(&format!("{n}: {text}")) {
            return false;
        }
    }
    if call_lines.len() > MAX_CALL_LINES {
        let more = call_lines.len() - MAX_CALL_LINES;
        return out.push_line(&format!("[+{more} more call sites]"));
    }
    true
}

#[cfg(test)]
mod tests {
    use adus_plugins::backend::Canned;

    use super::*;

    #[tokio::test]
    async fn start_reports_ready_and_drop_removes_the_scratch_dir() {
        let ws = Arc::new(RepoWorkspace::from_files(&[("a.rs", b"x")]));
        let index = CodeIndex::start(
            CodeIndexBackend::Canned(Canned::default()),
            Arc::clone(&ws),
            Duration::from_secs(60),
        )
        .await;
        assert_eq!(index.wait_ready().await, IndexState::Ready);
        assert_eq!(index.state(), IndexState::Ready);
        let scratch = index.scratch_path.clone();
        assert!(scratch.is_dir());
        assert!(
            !scratch.starts_with(ws.root()),
            "the scratch dir must sit outside the clone"
        );
        drop(index);
        for _ in 0..100 {
            if !scratch.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("scratch dir was not removed");
    }

    #[tokio::test]
    async fn state_is_indexing_until_the_build_ends_and_failure_is_unavailable() {
        let ws = Arc::new(RepoWorkspace::from_files(&[]));
        let slow = Canned {
            index_delay: Duration::from_millis(200),
            index_result: Err("boom".into()),
            ..Canned::default()
        };
        let index = CodeIndex::start_with(
            CodeIndexBackend::Canned(slow),
            ws,
            Duration::from_secs(60),
            Duration::from_secs(30),
        )
        .await;
        assert_eq!(index.state(), IndexState::Indexing);
        assert!(matches!(
            index.wait_ready().await,
            IndexState::Unavailable(reason) if reason.contains("boom")
        ));
    }

    #[tokio::test]
    async fn a_running_build_keeps_the_clone_alive_until_the_index_drops() {
        let ws = Arc::new(RepoWorkspace::from_files(&[("a.rs", b"x")]));
        let root = ws.root().to_path_buf();
        let slow = Canned {
            index_delay: Duration::from_secs(60),
            ..Canned::default()
        };
        let index =
            CodeIndex::start(CodeIndexBackend::Canned(slow), ws, Duration::from_secs(120)).await;
        // The caller let go of the clone, but the build still needs it.
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(root.is_dir(), "the clone went away under a running build");

        drop(index);
        for _ in 0..100 {
            if !root.exists() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the clone was not removed after the index dropped");
    }
}
