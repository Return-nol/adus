//! Read-only repository tools for the review agents (`read_file`, `grep`, `list_dir`,
//! `find_files`), run against a [`RepoWorkspace`] with a per-review [`ToolCache`].
//!
//! Arguments come from an LLM reading untrusted PR code, so every path goes through
//! [`RepoWorkspace`] validation, walks skip `.git` and secret files, and every result is capped.
//! Failures are returned to the model as `Error: ...` text so it can adjust its next call.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, PoisonError, RwLock};
use std::time::{Duration, Instant};

use adus_llm::{ToolCall, ToolDef};
use globset::{Glob, GlobMatcher};
use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::code_index::{
    CodeIndex, IndexState, NOT_READY_TEXT, QUERY_FAILED_TEXT, SYMBOL_FETCH_LIMIT, SymbolQuery,
    UNAVAILABLE_TEXT, render_callers, render_symbols,
};
use crate::prompt::truncate_with_marker;
use crate::redact::redact_secrets;
use crate::requirements::{self, Requirements};
use crate::workspace::{PathError, RepoPath, RepoWorkspace, is_secret_path};

/// Files larger than this are never read.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// A NUL byte in this many leading bytes marks a file as binary.
const BINARY_SNIFF_BYTES: usize = 8 * 1024;
const READ_MAX_LINES: u32 = 200;
const READ_MAX_CHARS: usize = 8_000;
const GREP_MAX_GROUPS: usize = 40;
const GREP_MAX_CHARS: usize = 8_000;
const GREP_CONTEXT_LINES: usize = 2;
const GREP_MAX_FILES: usize = 20_000;
/// Longest line `grep` prints; longer lines (minified code) are cut.
pub(crate) const GREP_MAX_LINE_CHARS: usize = 500;
const REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;
const LIST_MAX_ENTRIES: usize = 150;
const LIST_MAX_CHARS: usize = 4_000;
/// Room kept for the trailing truncation notes under a character cap.
pub(crate) const NOTE_RESERVE_CHARS: usize = 300;
const LINE_TRUNCATED: &str = " [line truncated]";
/// Longest model-supplied text (pattern, tool name, parser message) echoed back.
const MAX_ECHO_CHARS: usize = 200;
/// Longest symbol name `find_symbol` and `find_callers` pass to the index.
const MAX_SYMBOL_NAME_CHARS: usize = 200;
/// Wall-clock budget of one `grep` or `find_files` call. The 10 MB regex size limit bounds
/// memory, not time: a large pattern can push the regex engine to its slow O(pattern × text)
/// path, so the walk and the line loop stop when this runs out.
const SEARCH_TIME_BUDGET: Duration = Duration::from_secs(10);
/// `grep` matches only this many leading bytes of a line, bounding the cost of the one regex
/// call a deadline check cannot interrupt.
const GREP_LINE_WINDOW: usize = 64 * 1024;

/// Time and per-line bounds of the search tools. Fields so tests can shrink them.
#[derive(Debug, Clone, Copy)]
struct SearchLimits {
    time_budget: Duration,
    line_window: usize,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            time_budget: SEARCH_TIME_BUDGET,
            line_window: GREP_LINE_WINDOW,
        }
    }
}

#[derive(Deserialize)]
struct ReadFileArgs {
    path: String,
    start_line: Option<u32>,
    end_line: Option<u32>,
}

#[derive(Deserialize)]
struct GrepArgs {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    case_sensitive: Option<bool>,
}

#[derive(Default, Deserialize)]
struct ListDirArgs {
    path: Option<String>,
}

#[derive(Deserialize)]
struct FindFilesArgs {
    pattern: String,
    path: Option<String>,
}

#[derive(Deserialize)]
struct FindSymbolArgs {
    name: String,
    kind: Option<String>,
    path: Option<String>,
}

#[derive(Deserialize)]
struct FindCallersArgs {
    name: String,
    path: Option<String>,
}

/// What a tool call returns to the model. Error content always starts with `"Error: "`,
/// because some providers drop the error flag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ToolOutput {
    pub content: String,
    pub is_error: bool,
}

impl ToolOutput {
    fn ok(content: String) -> Self {
        Self {
            content,
            is_error: false,
        }
    }

    fn error(err: &ToolError) -> Self {
        Self {
            content: format!("Error: {err}"),
            is_error: true,
        }
    }
}

/// Why a tool call failed. The text is shown to the model, so it says how to adjust and never
/// contains absolute paths.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ToolError {
    #[error("unknown tool `{0}`; call only the tools you were given")]
    UnknownTool(String),
    #[error(
        "the arguments are not valid JSON ({0}); resend the call with a JSON object that matches the tool schema"
    )]
    UnparsableArgs(String),
    #[error("invalid arguments for {tool}: {message}; check the tool schema")]
    InvalidArgs { tool: &'static str, message: String },
    #[error("{}", path_error_message(.0))]
    Path(#[from] PathError),
    #[error("{0} not found; use list_dir or find_files to locate files")]
    NotFound(String),
    #[error("{0} is a directory; use list_dir to see its entries")]
    IsDirectory(String),
    #[error("{0} is not a directory; use read_file for files")]
    NotADirectory(String),
    #[error("file exceeds 2 MB limit; use grep instead")]
    TooLarge,
    #[error("binary file; only text files can be read, so read a source or text file instead")]
    Binary,
    #[error("cannot read the file ({0}); try another path or use list_dir to check it")]
    Io(#[from] std::io::Error),
    #[error("start_line {start} is past the end of {path} ({total} lines)")]
    PastEnd {
        path: String,
        start: u32,
        total: usize,
    },
    #[error("end_line must not be smaller than start_line")]
    BadRange,
    #[error("pattern must not be empty; pass a regular expression such as fn\\s+main")]
    EmptyPattern,
    #[error("invalid regex: {0}; simplify the pattern or escape special characters")]
    Regex(String),
    #[error("invalid glob pattern: {0}; use *, ** and {{a,b}} with / separators")]
    Glob(String),
}

fn path_error_message(err: &PathError) -> String {
    match err {
        PathError::Invalid(_) | PathError::EscapesRoot => {
            format!("{err}; use a path relative to the repository root, such as src/main.rs")
        }
        PathError::ForbiddenGitPath | PathError::SecretFile => format!("{err}; skip this path"),
    }
}

/// A read-only call with normalized arguments. Doubles as the [`ToolCache`] key, so calls that
/// differ only in spelling (`./src/a.rs`, default flags, an oversized line window) share a result.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum CacheKey {
    ReadFile {
        path: String,
        start: u32,
        end: u32,
    },
    Grep {
        pattern: String,
        path: String,
        glob: Option<String>,
        case_sensitive: bool,
    },
    ListDir {
        path: String,
    },
    FindFiles {
        pattern: String,
        path: String,
    },
    FindSymbol(SymbolQuery),
    FindCallers {
        name: String,
        path: Option<String>,
    },
}

/// Results of successful read-only calls, shared by every agent of one review. The lock is
/// only taken inside blocking tool work, never across an `.await`.
#[derive(Debug, Default)]
struct ToolCache {
    entries: RwLock<HashMap<CacheKey, String>>,
    hits: AtomicU64,
    /// Fresh results that had a secret masked (cache hits are not counted again).
    redacted: AtomicU64,
}

impl ToolCache {
    /// How many calls were answered from the cache.
    #[cfg(test)]
    fn hits(&self) -> u64 {
        self.hits.load(Ordering::Relaxed)
    }

    /// How many fresh tool results had a secret masked.
    fn redacted(&self) -> u64 {
        self.redacted.load(Ordering::Relaxed)
    }

    /// `text` with secrets masked; a masked result is counted.
    fn redact(&self, text: String) -> String {
        match redact_secrets(&text) {
            Cow::Owned(redacted) => {
                self.redacted.fetch_add(1, Ordering::Relaxed);
                redacted
            }
            Cow::Borrowed(_) => text,
        }
    }

    fn get(&self, key: &CacheKey) -> Option<String> {
        let entries = self.entries.read().unwrap_or_else(PoisonError::into_inner);
        let found = entries.get(key).cloned();
        if found.is_some() {
            self.hits.fetch_add(1, Ordering::Relaxed);
        }
        found
    }

    fn insert(&self, key: CacheKey, value: String) {
        self.entries
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(key, value);
    }
}

/// A parsed read-only tool call.
enum ReadOnlyCall {
    ReadFile(ReadFileArgs),
    Grep(GrepArgs),
    ListDir(ListDirArgs),
    FindFiles(FindFilesArgs),
}

impl ReadOnlyCall {
    fn parse(name: &str, args: &Value) -> Result<Self, ToolError> {
        let args = usable_args(args)?;
        match name {
            "read_file" => parse_args("read_file", args).map(Self::ReadFile),
            "grep" => parse_args("grep", args).map(Self::Grep),
            "list_dir" => parse_args("list_dir", args).map(Self::ListDir),
            "find_files" => parse_args("find_files", args).map(Self::FindFiles),
            other => Err(ToolError::UnknownTool(excerpt(other, MAX_ECHO_CHARS))),
        }
    }

    /// Resolves paths and defaults into `(CacheKey, RepoPath)`. Touches the filesystem once.
    fn normalize(&self, ws: &RepoWorkspace) -> Result<(CacheKey, RepoPath), ToolError> {
        let resolve_opt = |path: Option<&str>| -> Result<RepoPath, ToolError> {
            Ok(ws.resolve_or_root(path.map_or("", str::trim))?)
        };
        match self {
            Self::ReadFile(args) => {
                let path = ws.resolve(args.path.trim())?;
                let start = args.start_line.unwrap_or(1).max(1);
                let last_allowed = start.saturating_add(READ_MAX_LINES - 1);
                let end = match args.end_line {
                    Some(end) if end < start => return Err(ToolError::BadRange),
                    Some(end) => end.min(last_allowed),
                    None => last_allowed,
                };
                let key = CacheKey::ReadFile {
                    path: path.rel().to_owned(),
                    start,
                    end,
                };
                Ok((key, path))
            }
            Self::Grep(args) => {
                if args.pattern.is_empty() {
                    return Err(ToolError::EmptyPattern);
                }
                let path = resolve_opt(args.path.as_deref())?;
                let key = CacheKey::Grep {
                    pattern: args.pattern.clone(),
                    path: path.rel().to_owned(),
                    glob: args
                        .glob
                        .as_deref()
                        .map(str::trim)
                        .filter(|g| !g.is_empty())
                        .map(str::to_owned),
                    case_sensitive: args.case_sensitive.unwrap_or(true),
                };
                Ok((key, path))
            }
            Self::ListDir(args) => {
                let path = resolve_opt(args.path.as_deref())?;
                let key = CacheKey::ListDir {
                    path: path.rel().to_owned(),
                };
                Ok((key, path))
            }
            Self::FindFiles(args) => {
                let path = resolve_opt(args.path.as_deref())?;
                let key = CacheKey::FindFiles {
                    pattern: args.pattern.trim().to_owned(),
                    path: path.rel().to_owned(),
                };
                Ok((key, path))
            }
        }
    }
}

/// `args` as a JSON value the tools can deserialize: `null` becomes `{}`, and the shape OpenAI
/// hands back for arguments it could not parse (see `adus_llm`) is an error.
fn usable_args(args: &Value) -> Result<&Value, ToolError> {
    static EMPTY: LazyLock<Value> = LazyLock::new(|| json!({}));
    if let Some(reason) = args.get("__raw_parse_error") {
        let reason = reason.as_str().unwrap_or("malformed arguments");
        return Err(ToolError::UnparsableArgs(excerpt(reason, MAX_ECHO_CHARS)));
    }
    Ok(if args.is_null() { &EMPTY } else { args })
}

/// A parsed `find_symbol` or `find_callers` call with normalized arguments.
enum IndexCall {
    Symbol(SymbolQuery),
    Callers { name: String, path: Option<String> },
}

impl IndexCall {
    /// `None` for any other tool name.
    fn parse(name: &str, args: &Value) -> Option<Result<Self, ToolError>> {
        match name {
            "find_symbol" => Some(Self::parse_symbol(args)),
            "find_callers" => Some(Self::parse_callers(args)),
            _ => None,
        }
    }

    fn parse_symbol(args: &Value) -> Result<Self, ToolError> {
        let args: FindSymbolArgs = parse_args("find_symbol", usable_args(args)?)?;
        Ok(Self::Symbol(SymbolQuery {
            name: symbol_name("find_symbol", &args.name)?,
            kind: args
                .kind
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
                .map(str::to_owned),
            path: path_filter(args.path.as_deref()),
        }))
    }

    fn parse_callers(args: &Value) -> Result<Self, ToolError> {
        let args: FindCallersArgs = parse_args("find_callers", usable_args(args)?)?;
        Ok(Self::Callers {
            name: symbol_name("find_callers", &args.name)?,
            path: path_filter(args.path.as_deref()),
        })
    }

    fn key(&self) -> CacheKey {
        match self {
            Self::Symbol(query) => CacheKey::FindSymbol(query.clone()),
            Self::Callers { name, path } => CacheKey::FindCallers {
                name: name.clone(),
                path: path.clone(),
            },
        }
    }
}

/// The symbol name to look up: trimmed, not empty, not huge. Everything else (`-x`, `a.b(`,
/// `x|y`) is passed on as it is; the index takes the name literally.
fn symbol_name(tool: &'static str, name: &str) -> Result<String, ToolError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(ToolError::InvalidArgs {
            tool,
            message: "name must not be empty".to_owned(),
        });
    }
    if name.chars().count() > MAX_SYMBOL_NAME_CHARS {
        return Err(ToolError::InvalidArgs {
            tool,
            message: format!("name is longer than {MAX_SYMBOL_NAME_CHARS} characters"),
        });
    }
    Ok(name.to_owned())
}

/// A directory or file prefix filter: `/`-separated, no leading `./` and no trailing `/`.
/// `None` for no filter (empty, `.` or `/`).
fn path_filter(path: Option<&str>) -> Option<String> {
    let path = path?.trim().replace('\\', "/");
    let path = path.trim_start_matches("./").trim_matches('/');
    (!path.is_empty() && path != ".").then(|| path.to_owned())
}

fn parse_args<T: DeserializeOwned>(tool: &'static str, args: &Value) -> Result<T, ToolError> {
    T::deserialize(args).map_err(|e| ToolError::InvalidArgs {
        tool,
        message: e.to_string(),
    })
}

static READ_ONLY_DEFS: LazyLock<Vec<ToolDef>> = LazyLock::new(read_only_defs);
static READ_ONLY_DEFS_WITH_INDEX: LazyLock<Vec<ToolDef>> = LazyLock::new(|| {
    let mut defs = read_only_defs();
    defs.extend(index_defs());
    defs
});

const SEARCH_REQUIREMENTS: &str = "search_requirements";

static SEARCH_REQUIREMENTS_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
    tool_def(
        SEARCH_REQUIREMENTS,
        "Search the full text of the linked work items, stories and PRD files; returns the \
         best-matching sections.",
        json!({
            "query": prop("string", "Words to look for, e.g. the feature, rule or behaviour the finding is about.")
        }),
        &["query"],
    )
});

#[derive(Deserialize)]
struct SearchRequirementsArgs {
    query: String,
}

/// The read-only tools bound to one workspace and cache.
#[derive(Debug)]
pub(crate) struct Toolbox {
    /// Set when the review has a code index; then `find_symbol` and `find_callers` exist.
    /// Declared before `workspace` on purpose: fields drop in order, so the index stops its
    /// build before this toolbox lets go of the clone (the build task also holds the clone).
    code_index: Option<Arc<CodeIndex>>,
    workspace: Arc<RepoWorkspace>,
    cache: Arc<ToolCache>,
    limits: SearchLimits,
    /// Set on the Verifier's toolbox when the PR has requirements; then `search_requirements`
    /// exists.
    requirements: Option<Arc<Requirements>>,
}

impl Toolbox {
    pub(crate) fn new(workspace: Arc<RepoWorkspace>) -> Self {
        Self {
            workspace,
            cache: Arc::new(ToolCache::default()),
            limits: SearchLimits::default(),
            code_index: None,
            requirements: None,
        }
    }

    /// The same tools on the same workspace and cache, plus `search_requirements` over `req`.
    pub(crate) fn with_requirements(&self, req: Arc<Requirements>) -> Toolbox {
        Toolbox {
            code_index: self.code_index.clone(),
            workspace: Arc::clone(&self.workspace),
            cache: Arc::clone(&self.cache),
            limits: self.limits,
            requirements: Some(req),
        }
    }

    /// Adds `find_symbol` and `find_callers`, answered from `index`.
    pub(crate) fn with_code_index(mut self, index: Arc<CodeIndex>) -> Self {
        self.code_index = Some(index);
        self
    }

    pub(crate) fn has_code_index(&self) -> bool {
        self.code_index.is_some()
    }

    /// How many fresh tool results of this review had a secret masked.
    pub(crate) fn redacted_outputs(&self) -> u64 {
        self.cache.redacted()
    }

    /// Definitions of `read_file`, `grep`, `list_dir` and `find_files`, in that order, then
    /// `find_symbol` and `find_callers` when the review has a code index, then
    /// `search_requirements` when this toolbox has requirements.
    pub(crate) fn read_only_tool_defs(&self) -> Vec<ToolDef> {
        let mut defs = if self.has_code_index() {
            READ_ONLY_DEFS_WITH_INDEX.clone()
        } else {
            READ_ONLY_DEFS.clone()
        };
        if self.requirements.is_some() {
            defs.push(SEARCH_REQUIREMENTS_DEF.clone());
        }
        defs
    }

    /// Runs one read-only tool call off the async runtime. Never panics; failures come back as
    /// `is_error` outputs.
    pub(crate) async fn execute_read_only(&self, name: &str, args: &Value) -> ToolOutput {
        if let (Some(req), SEARCH_REQUIREMENTS) = (&self.requirements, name) {
            return self.search_requirements(Arc::clone(req), args).await;
        }
        if let (Some(index), Some(parsed)) = (&self.code_index, IndexCall::parse(name, args)) {
            return match parsed {
                Ok(call) => self.execute_index_call(index, call).await,
                Err(err) => ToolOutput::error(&err),
            };
        }
        let call = match ReadOnlyCall::parse(name, args) {
            Ok(call) => call,
            Err(err) => return ToolOutput::error(&err),
        };
        let workspace = Arc::clone(&self.workspace);
        let cache = Arc::clone(&self.cache);
        let limits = self.limits;
        let task =
            tokio::task::spawn_blocking(move || run_cached(&workspace, &cache, &call, limits));
        match task.await {
            Ok(Ok(content)) => ToolOutput::ok(content),
            Ok(Err(err)) => ToolOutput::error(&err),
            Err(join) => {
                tracing::error!(tool = name, error = %join, "read-only tool task failed");
                ToolOutput {
                    content: "Error: the tool failed unexpectedly; try a narrower request".into(),
                    is_error: true,
                }
            }
        }
    }

    /// Answers a `search_requirements` call from the PR's requirements (no LLM call), off the
    /// async runtime; the answer is redacted like every other tool output.
    async fn search_requirements(&self, req: Arc<Requirements>, args: &Value) -> ToolOutput {
        let args: SearchRequirementsArgs =
            match usable_args(args).and_then(|args| parse_args(SEARCH_REQUIREMENTS, args)) {
                Ok(args) => args,
                Err(err) => return ToolOutput::error(&err),
            };
        let task =
            tokio::task::spawn_blocking(move || requirements::search(&req.full, &args.query));
        match task.await {
            Ok(text) => ToolOutput::ok(self.cache.redact(text)),
            Err(join) => {
                tracing::error!(error = %join, "search_requirements task failed");
                ToolOutput {
                    content: "Error: the tool failed unexpectedly; try a narrower request".into(),
                    is_error: true,
                }
            }
        }
    }

    /// Answers a `find_symbol` or `find_callers` call from the code index. An index that is
    /// still building, failed, or cannot answer gives a plain `grep` hint, not an error, so the
    /// agent loop carries on; those answers are not cached.
    async fn execute_index_call(&self, index: &CodeIndex, call: IndexCall) -> ToolOutput {
        let key = call.key();
        if let Some(hit) = self.cache.get(&key) {
            return ToolOutput::ok(hit);
        }
        match index.wait_ready().await {
            IndexState::Ready => {}
            IndexState::Indexing => return ToolOutput::ok(NOT_READY_TEXT.to_owned()),
            IndexState::Unavailable(_) => return ToolOutput::ok(UNAVAILABLE_TEXT.to_owned()),
        }
        let workspace = Arc::clone(&self.workspace);
        let rendered = match call {
            IndexCall::Symbol(query) => {
                match index.symbols(&query.name, SYMBOL_FETCH_LIMIT).await {
                    Ok(hits) => {
                        tokio::task::spawn_blocking(move || {
                            render_symbols(&workspace, &query, hits)
                        })
                        .await
                    }
                    Err(err) => return index_query_failed(&err),
                }
            }
            IndexCall::Callers { name, path } => match index.callers(&name).await {
                Ok(hits) => {
                    tokio::task::spawn_blocking(move || {
                        render_callers(&workspace, &name, path.as_deref(), hits)
                    })
                    .await
                }
                Err(err) => return index_query_failed(&err),
            },
        };
        match rendered {
            Ok(text) => {
                let text = self.cache.redact(text);
                self.cache.insert(key, text.clone());
                ToolOutput::ok(text)
            }
            Err(join) => {
                tracing::error!(error = %join, "code index tool task failed");
                ToolOutput {
                    content: "Error: the tool failed unexpectedly; try a narrower request".into(),
                    is_error: true,
                }
            }
        }
    }

    /// The path a `read_file` call opens, as [`RepoWorkspace`] resolves it. `None` for any other
    /// tool, unparsable arguments, or a path that is not an existing file in the workspace. The
    /// path is resolved off the async runtime (`spawn_blocking`).
    pub(crate) async fn read_file_path(&self, call: &ToolCall) -> Option<String> {
        if call.name != "read_file" {
            return None;
        }
        let args: ReadFileArgs = ReadFileArgs::deserialize(&call.arguments).ok()?;
        let ws = Arc::clone(&self.workspace);
        tokio::task::spawn_blocking(move || {
            ws.resolve_existing_file(args.path.trim())
                .ok()
                .map(|path| path.rel().to_owned())
        })
        .await
        .ok()
        .flatten()
    }

    /// [`read_head_file_capped_sync`] run off the async runtime (`spawn_blocking`).
    pub(crate) async fn read_head_file_capped(
        &self,
        rel_path: &str,
        max_lines: usize,
        max_chars: usize,
    ) -> Option<String> {
        let ws = Arc::clone(&self.workspace);
        let cache = Arc::clone(&self.cache);
        let rel = rel_path.to_owned();
        tokio::task::spawn_blocking(move || {
            read_head_file_capped_sync(&ws, &cache, &rel, max_lines, max_chars)
        })
        .await
        .ok()
        .flatten()
    }

    /// [`read_file_snippet_sync`] run off the async runtime (`spawn_blocking`).
    pub(crate) async fn read_file_snippet(
        &self,
        path: &str,
        center_line: u32,
        radius: u32,
    ) -> Option<String> {
        let ws = Arc::clone(&self.workspace);
        let path = path.to_owned();
        tokio::task::spawn_blocking(move || read_file_snippet_sync(&ws, &path, center_line, radius))
            .await
            .ok()
            .flatten()
    }
}

fn index_query_failed(err: &adus_plugins::codegraph::RunError) -> ToolOutput {
    // The error text can hold paths from the index process, so it is logged, never shown.
    tracing::debug!(error = %err, "code index query failed");
    ToolOutput::ok(QUERY_FAILED_TEXT.to_owned())
}

/// The `(first, shown)` line range from the `[<path>: lines X-Y of Z]` header of a successful
/// `read_file` result; `(0, 0)` for an empty file. `None` when the output has no such header.
pub(crate) fn parse_read_header_range(output: &str) -> Option<(u32, u32)> {
    let header = output.lines().next()?.strip_suffix(']')?;
    let (head, _total) = header.rsplit_once(" of ")?;
    let (_, range) = head.rsplit_once(": lines ")?;
    let (first, shown) = range.split_once('-')?;
    Some((first.parse().ok()?, shown.parse().ok()?))
}

/// Lines `center_line ± radius` of `path` in the `read_file` format, or `None` on any
/// failure (bad path, secret, binary, too large, line out of range). Blocking.
///
/// The text is raw: never redacted and never cached, so the Verifier sees a hardcoded
/// secret the finding is about.
fn read_file_snippet_sync(
    ws: &RepoWorkspace,
    path: &str,
    center_line: u32,
    radius: u32,
) -> Option<String> {
    let target = ws.resolve(path.trim()).ok()?;
    let start = center_line.saturating_sub(radius).max(1);
    let end = center_line
        .saturating_add(radius)
        .min(start.saturating_add(READ_MAX_LINES - 1));
    read_file(&target, start, end).ok()
}

/// The whole of `rel_path` as `{n}: {line}` rows with secrets masked, or `None` when the path is
/// not a readable text file in the workspace, the file is empty, or it has more than `max_lines`
/// lines or its raw text (before numbering) more than `max_chars` characters. It bypasses
/// `cache`, but a masked secret counts in its `redacted`. Blocking.
fn read_head_file_capped_sync(
    ws: &RepoWorkspace,
    cache: &ToolCache,
    rel_path: &str,
    max_lines: usize,
    max_chars: usize,
) -> Option<String> {
    let target = ws.resolve_existing_file(rel_path.trim()).ok()?;
    let text = read_text(target.abs()).ok()?;
    let line_count = text.lines().count();
    if line_count == 0 || line_count > max_lines || text.chars().count() > max_chars {
        return None;
    }
    let mut numbered = String::with_capacity(text.len() + line_count * 6);
    for (n, line) in (1..).zip(text.lines()) {
        if n > 1 {
            numbered.push('\n');
        }
        push_numbered_row(&mut numbered, n, line);
    }
    if let Cow::Owned(redacted) = redact_secrets(&numbered) {
        cache.redacted.fetch_add(1, Ordering::Relaxed);
        return Some(redacted);
    }
    Some(numbered)
}

/// Appends `line` as a `{n}: {line}` row of `read_file` output, without a newline.
fn push_numbered_row(out: &mut String, n: usize, line: &str) {
    let _ = write!(out, "{n}: {line}");
}

/// Runs `call` through the cache. Fresh content is redacted before it is cached, so cached
/// entries hold the redacted text.
fn run_cached(
    ws: &RepoWorkspace,
    cache: &ToolCache,
    call: &ReadOnlyCall,
    limits: SearchLimits,
) -> Result<String, ToolError> {
    let (key, target) = call.normalize(ws)?;
    if let Some(hit) = cache.get(&key) {
        return Ok(hit);
    }
    let mut found = run_uncached(ws, &key, &target, limits)?;
    found.text = cache.redact(found.text);
    // A cut caused by load is not deterministic: a later identical call gets a fresh try.
    if !found.time_cut {
        cache.insert(key, found.text.clone());
    }
    Ok(found.text)
}

/// Runs one normalized call against the workspace: raw text, no cache.
fn run_uncached(
    ws: &RepoWorkspace,
    key: &CacheKey,
    target: &RepoPath,
    limits: SearchLimits,
) -> Result<ToolText, ToolError> {
    let found = match key {
        CacheKey::ReadFile { start, end, .. } => {
            ToolText::complete(read_file(target, *start, *end)?)
        }
        CacheKey::Grep {
            pattern,
            glob,
            case_sensitive,
            ..
        } => grep(
            ws,
            target,
            pattern,
            glob.as_deref(),
            *case_sensitive,
            limits,
        )?,
        CacheKey::ListDir { .. } => ToolText::complete(list_dir(target)?),
        CacheKey::FindFiles { pattern, .. } => find_files(ws, target, pattern, limits)?,
        // Answered by `Toolbox::execute_index_call`; a `ReadOnlyCall` never carries these keys.
        CacheKey::FindSymbol(_) | CacheKey::FindCallers { .. } => {
            return Err(ToolError::UnknownTool("code index tool".to_owned()));
        }
    };
    Ok(found)
}

/// The text of a read-only call, and whether the search time budget cut it short.
struct ToolText {
    text: String,
    time_cut: bool,
}

impl ToolText {
    fn complete(text: String) -> Self {
        Self {
            text,
            time_cut: false,
        }
    }
}

/// Reads a text file of at most 2 MB without a NUL byte in its first 8 KB. Invalid UTF-8 is
/// replaced, not rejected.
pub(crate) fn read_text(abs: &Path) -> Result<String, ToolError> {
    let file = File::open(abs)?;
    if file.metadata()?.len() > MAX_FILE_BYTES {
        return Err(ToolError::TooLarge);
    }
    let mut bytes = Vec::new();
    // `take` guards against a file that grew after the size check.
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(ToolError::TooLarge);
    }
    if bytes.iter().take(BINARY_SNIFF_BYTES).any(|&b| b == 0) {
        return Err(ToolError::Binary);
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_file(path: &RepoPath, start: u32, end: u32) -> Result<String, ToolError> {
    let rel = path.rel();
    if path.abs().is_dir() {
        return Err(ToolError::IsDirectory(rel.to_owned()));
    }
    if !path.abs().is_file() {
        return Err(ToolError::NotFound(rel.to_owned()));
    }
    let text = read_text(path.abs())?;
    // `lines` also strips the `\r` of CRLF endings.
    let lines: Vec<&str> = text.lines().collect();
    let total = lines.len();
    if total == 0 {
        return Ok(format!("[{rel}: lines 0-0 of 0]"));
    }
    let first = start as usize;
    if first > total {
        return Err(ToolError::PastEnd {
            path: rel.to_owned(),
            start,
            total,
        });
    }
    let last = (end as usize).min(total);
    // The final header is never longer than this one (its end line is at most `last`).
    let header_chars = format!("[{rel}: lines {first}-{last} of {total}]\n")
        .chars()
        .count();
    let mut budget = READ_MAX_CHARS.saturating_sub(header_chars);
    let mut body = String::new();
    let mut shown = first - 1;
    for (n, line) in (first..=last).zip(&lines[first - 1..last]) {
        let prefix_chars = n.checked_ilog10().unwrap_or(0) as usize + 3;
        let needed = prefix_chars + line.chars().count() + 1;
        if needed > budget {
            if body.is_empty() {
                // A single huge line (minified code): show its start rather than nothing.
                let room = budget.saturating_sub(prefix_chars + LINE_TRUNCATED.len() + 1);
                let _ = write!(body, "{n}: ");
                body.extend(line.chars().take(room));
                body.push_str(LINE_TRUNCATED);
                body.push('\n');
                shown = n;
            }
            break;
        }
        budget -= needed;
        push_numbered_row(&mut body, n, line);
        body.push('\n');
        shown = n;
    }
    body.pop();
    Ok(format!("[{rel}: lines {first}-{shown} of {total}]\n{body}"))
}

/// A walk below `dir` that honours `.gitignore` inside the clone only and never yields `.git`
/// or secret paths.
fn walk(ws: &RepoWorkspace, dir: &Path) -> ignore::Walk {
    let root = ws.root().to_path_buf();
    WalkBuilder::new(dir)
        .hidden(false)
        .git_ignore(true)
        .git_exclude(true)
        .require_git(false)
        .parents(false)
        .git_global(false)
        .ignore(false)
        .follow_links(false)
        .sort_by_file_name(|a, b| a.cmp(b))
        .filter_entry(move |entry| {
            relative(&root, entry.path()).is_some_and(|rel| !is_secret_path(&rel))
        })
        .build()
}

/// `path` relative to `root`, `/`-separated.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// Walks files under `target` until `deadline` passes or `visit` breaks. Returns `true` when
/// `deadline` cut the walk short.
fn walk_files(
    ws: &RepoWorkspace,
    target: &RepoPath,
    deadline: Instant,
    mut visit: impl FnMut(String, PathBuf) -> ControlFlow<()>,
) -> bool {
    let root = ws.root();
    for entry in walk(ws, target.abs()).filter_map(Result::ok) {
        if Instant::now() >= deadline {
            return true;
        }
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(rel) = relative(root, entry.path()) else {
            continue;
        };
        if visit(rel, entry.into_path()).is_break() {
            return false;
        }
    }
    false
}

fn expect_dir(path: &RepoPath) -> Result<(), ToolError> {
    if path.abs().is_file() {
        Err(ToolError::NotADirectory(path.rel().to_owned()))
    } else if !path.abs().is_dir() {
        Err(ToolError::NotFound(path.rel().to_owned()))
    } else {
        Ok(())
    }
}

fn compile_glob(pattern: &str) -> Result<GlobMatcher, ToolError> {
    Glob::new(pattern)
        .map(|g| g.compile_matcher())
        .map_err(|e| ToolError::Glob(excerpt(&e.to_string(), MAX_ECHO_CHARS)))
}

/// Output under a character cap that counts what it holds.
pub(crate) struct Capped {
    pub(crate) text: String,
    chars: usize,
    limit: usize,
}

impl Capped {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            chars: 0,
            limit,
        }
    }

    /// Appends `line` plus a newline, or returns `false` if it would pass the cap.
    pub(crate) fn push_line(&mut self, line: &str) -> bool {
        let len = line.chars().count() + 1;
        if self.chars + len > self.limit {
            return false;
        }
        self.text.push_str(line);
        self.text.push('\n');
        self.chars += len;
        true
    }
}

fn grep(
    ws: &RepoWorkspace,
    target: &RepoPath,
    pattern: &str,
    glob: Option<&str>,
    case_sensitive: bool,
    limits: SearchLimits,
) -> Result<ToolText, ToolError> {
    let deadline = Instant::now() + limits.time_budget;
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(!case_sensitive)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| ToolError::Regex(excerpt(&e.to_string(), MAX_ECHO_CHARS)))?;
    let glob = glob.map(compile_glob).transpose()?;
    if !target.abs().exists() {
        return Err(ToolError::NotFound(target.rel().to_owned()));
    }

    let mut search = GrepSearch {
        regex: &regex,
        deadline,
        line_window: limits.line_window,
        out: Capped::new(GREP_MAX_CHARS - NOTE_RESERVE_CHARS),
        groups: 0,
        long_lines: 0,
        scanned: 0,
        skipped: 0,
        truncated: None,
        timed_out: false,
    };
    let walk_timed_out = walk_files(ws, target, deadline, |file_rel, abs| {
        if glob.as_ref().is_some_and(|g| !g.is_match(&file_rel)) {
            return ControlFlow::Continue(());
        }
        if search.scanned == GREP_MAX_FILES {
            search.truncated = Some(format!(
                "stopped after scanning {GREP_MAX_FILES} files; narrow path or glob"
            ));
            return ControlFlow::Break(());
        }
        search.scanned += 1;
        let Ok(text) = read_text(&abs) else {
            search.skipped += 1;
            return ControlFlow::Continue(());
        };
        if let Err(reason) = search.file(&file_rel, &text) {
            search.truncated = Some(reason);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    if walk_timed_out {
        search.timed_out = true;
        search.truncated = Some(time_limit_note());
    }

    let mut result = search.out.text;
    if search.groups == 0 && search.truncated.is_none() {
        let place = if target.rel().is_empty() {
            "the repository"
        } else {
            target.rel()
        };
        let pattern = excerpt(pattern, MAX_ECHO_CHARS);
        result = format!("No matches for `{pattern}` in {place}.\n");
    }
    if search.skipped > 0 {
        let _ = writeln!(
            result,
            "[{} file(s) skipped: binary, unreadable or larger than 2 MB]",
            search.skipped
        );
    }
    if search.long_lines > 0 {
        let kib = limits.line_window / 1024;
        let _ = writeln!(
            result,
            "[search truncated: {} line(s) longer than {kib} KiB were only searched in their first {kib} KiB]",
            search.long_lines
        );
    }
    if let Some(reason) = search.truncated {
        let _ = writeln!(result, "[search truncated: {reason}]");
    }
    result.pop();
    Ok(ToolText {
        text: result,
        time_cut: search.timed_out,
    })
}

fn time_limit_note() -> String {
    "time limit reached; narrow the pattern, path or glob".to_owned()
}

/// State of one `grep` call across files.
struct GrepSearch<'r> {
    regex: &'r Regex,
    deadline: Instant,
    line_window: usize,
    out: Capped,
    groups: usize,
    /// Lines matched only within their first `line_window` bytes.
    long_lines: usize,
    scanned: usize,
    skipped: usize,
    truncated: Option<String>,
    /// The deadline passed before the search finished.
    timed_out: bool,
}

impl GrepSearch<'_> {
    /// Appends the match groups of one file. `Err` carries the truncation reason; matches
    /// found before the deadline are still shown.
    fn file(&mut self, rel: &str, text: &str) -> Result<(), String> {
        let lines: Vec<&str> = text.lines().collect();
        let mut matches = Vec::new();
        let mut timed_out = false;
        for (i, line) in lines.iter().enumerate() {
            if Instant::now() >= self.deadline {
                timed_out = true;
                break;
            }
            let window = if line.len() > self.line_window {
                self.long_lines += 1;
                &line[..line.floor_char_boundary(self.line_window)]
            } else {
                line
            };
            if self.regex.is_match(window) {
                matches.push(i);
            }
        }
        self.render(rel, &lines, &matches)?;
        if timed_out {
            self.timed_out = true;
            return Err(time_limit_note());
        }
        Ok(())
    }

    /// Prints `matches` (sorted line indexes) with their context, merging nearby windows.
    fn render(&mut self, rel: &str, lines: &[&str], matches: &[usize]) -> Result<(), String> {
        let mut windows: Vec<(usize, usize)> = Vec::new();
        for &m in matches {
            let from = m.saturating_sub(GREP_CONTEXT_LINES);
            let to = (m + GREP_CONTEXT_LINES).min(lines.len() - 1);
            match windows.last_mut() {
                Some(last) if from <= last.1 + 1 => last.1 = to,
                _ => windows.push((from, to)),
            }
        }
        let char_limit = || {
            format!("{GREP_MAX_CHARS} character limit reached; narrow the pattern, path or glob")
        };
        for (from, to) in windows {
            if self.groups == GREP_MAX_GROUPS {
                return Err(format!(
                    "{GREP_MAX_GROUPS} match group limit reached; narrow the pattern, path or glob"
                ));
            }
            let separator_ok = self.out.text.is_empty() || self.out.push_line("");
            if !separator_ok || !self.out.push_line(rel) {
                return Err(char_limit());
            }
            self.groups += 1;
            for (i, line) in lines.iter().enumerate().take(to + 1).skip(from) {
                let mark = if matches.binary_search(&i).is_ok() {
                    '>'
                } else {
                    '-'
                };
                let line = excerpt(line, GREP_MAX_LINE_CHARS);
                if !self.out.push_line(&format!("{}{mark} {line}", i + 1)) {
                    return Err(char_limit());
                }
            }
        }
        Ok(())
    }
}

/// `text` cut to `max` characters, marked when cut. Keeps model-supplied text (patterns,
/// tool names, parser messages) and minified lines from flooding the output.
pub(crate) fn excerpt(text: &str, max: usize) -> String {
    truncate_with_marker(text, max, LINE_TRUNCATED).into_owned()
}

fn list_dir(dir: &RepoPath) -> Result<String, ToolError> {
    expect_dir(dir)?;
    let rel = dir.rel();
    let mut entries: Vec<(String, bool)> = std::fs::read_dir(dir.abs())?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_dir = entry.file_type().ok()?.is_dir();
            (!is_secret_path(&name)).then_some((name, is_dir))
        })
        .collect();
    entries.sort();
    let total = entries.len();
    let shown_dir = if rel.is_empty() { "." } else { rel };
    let noun = if total == 1 { "entry" } else { "entries" };
    let mut out = Capped::new(LIST_MAX_CHARS - NOTE_RESERVE_CHARS);
    out.push_line(&format!("[{shown_dir}: {total} {noun}]"));
    let mut shown = 0;
    for (name, is_dir) in entries.iter().take(LIST_MAX_ENTRIES) {
        let line = if *is_dir {
            format!("{name}/")
        } else {
            name.clone()
        };
        if !out.push_line(&line) {
            break;
        }
        shown += 1;
    }
    let mut result = out.text;
    if shown < total {
        let _ = writeln!(
            result,
            "[listing truncated: showing {shown} of {total} entries]"
        );
    }
    result.pop();
    Ok(result)
}

fn find_files(
    ws: &RepoWorkspace,
    dir: &RepoPath,
    pattern: &str,
    limits: SearchLimits,
) -> Result<ToolText, ToolError> {
    let deadline = Instant::now() + limits.time_budget;
    let glob = compile_glob(pattern)?;
    expect_dir(dir)?;
    let mut found: Vec<String> = Vec::new();
    let timed_out = walk_files(ws, dir, deadline, |rel, _| {
        if glob.is_match(&rel) {
            found.push(rel);
            // One extra match tells whether the list was cut.
            if found.len() > LIST_MAX_ENTRIES {
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    });
    let more = found.len() > LIST_MAX_ENTRIES;
    found.truncate(LIST_MAX_ENTRIES);
    found.sort();
    let mut out = Capped::new(LIST_MAX_CHARS - NOTE_RESERVE_CHARS);
    if found.is_empty() {
        let pattern = excerpt(pattern, MAX_ECHO_CHARS);
        out.push_line(&format!("No files match `{pattern}`."));
    }
    let mut shown = 0;
    for path in &found {
        if !out.push_line(path) {
            break;
        }
        shown += 1;
    }
    let mut result = out.text;
    if more || shown < found.len() {
        let _ = writeln!(
            result,
            "[results truncated: showing {shown} matches; narrow the pattern or path]"
        );
    }
    if timed_out {
        result.push_str("[results truncated: time limit reached; narrow the pattern or path]\n");
    }
    result.pop();
    Ok(ToolText {
        text: result,
        time_cut: timed_out,
    })
}

fn prop(ty: &str, description: &str) -> Value {
    json!({"type": ty, "description": description})
}

fn tool_def(name: &str, description: &str, properties: Value, required: &[&str]) -> ToolDef {
    let mut parameters = json!({
        "type": "object",
        "properties": properties,
    });
    if !required.is_empty()
        && let Some(obj) = parameters.as_object_mut()
    {
        obj.insert("required".into(), json!(required));
    }
    ToolDef {
        name: name.into(),
        description: description.into(),
        parameters,
    }
}

fn read_only_defs() -> Vec<ToolDef> {
    vec![
        tool_def(
            "read_file",
            "Read a text file from the pull request's head checkout. Returns at most \
             200 lines and 8,000 characters, starting with a header \
             `[<path>: lines <start>-<end> of <total>]`, then one `<line number>: <text>` row \
             per line. When <end> is below <total>, call again with start_line = <end> + 1. \
             Refuses binary files, files over 2 MB (use grep instead), secret files and .git.",
            json!({
                "path": prop("string", "File path relative to the repository root, with / separators, e.g. src/main.rs"),
                "start_line": prop("integer", "First line to return, 1-based. Defaults to 1."),
                "end_line": prop("integer", "Last line to return, inclusive. Defaults to start_line + 199.")
            }),
            &["path"],
        ),
        tool_def(
            "grep",
            "Search file contents with a regular expression (Rust regex syntax, \
             matched per line). Skips .gitignore'd, binary, secret and .git files and files \
             over 2 MB. Output: groups separated by a blank line; each group starts with the \
             file path, then lines `<n>> <text>` for matches and `<n>- <text>` for up to 2 \
             context lines around them. Stops at 40 groups, 8,000 characters, 20,000 files \
             scanned or 10 seconds and then ends with `[search truncated: ...]`. Only the \
             first 64 KiB of each line is searched; printed lines longer than 500 characters \
             are cut.",
            json!({
                "pattern": prop("string", "Regular expression to search for."),
                "path": prop("string", "Directory or file to search, relative to the repository root. Defaults to the whole repository."),
                "glob": prop("string", "Only search files whose path relative to the repository root matches this glob; * also matches /, so *.rs finds Rust files at any depth."),
                "case_sensitive": prop("boolean", "Match case exactly. Defaults to true.")
            }),
            &["pattern"],
        ),
        tool_def(
            "list_dir",
            "List the immediate entries of a directory. Output: a header \
             `[<dir>: <count> entries]`, then one name per line sorted alphabetically, with \
             a trailing / for directories. Secret files and .git are hidden. Shows at most \
             150 entries and 4,000 characters, then `[listing truncated: ...]`.",
            json!({
                "path": prop("string", "Directory relative to the repository root. Defaults to the root.")
            }),
            &[],
        ),
        tool_def(
            "find_files",
            "Find files whose path relative to the repository root matches a glob. \
             * also matches /, so *.rs finds Rust files at any depth; use **/name.ext for a \
             file name in any directory. Skips .gitignore'd, secret and .git files. Output: \
             one path per line, sorted, at most 150 paths and 4,000 characters; stops after \
             10 seconds. A cut list ends with `[results truncated: ...]`.",
            json!({
                "pattern": prop("string", "Glob matched against paths relative to the repository root, e.g. **/Cargo.toml or src/**/*.ts"),
                "path": prop("string", "Only search below this directory, relative to the repository root. Defaults to the root.")
            }),
            &["pattern"],
        ),
    ]
}

/// `find_symbol` and `find_callers`, offered only when the review has a code index.
fn index_defs() -> Vec<ToolDef> {
    vec![
        tool_def(
            "find_symbol",
            "Find where a symbol (function, method, struct, class, trait, enum, ...) is defined, \
             using the code index built for this checkout. The index search is fuzzy, so \
             definitions whose name or qualified name (such as Cache::fetch) equals `name` \
             exactly are listed first, then the other matches. Output: a header \
             `[find_symbol `<name>`: <count> definitions]`, then per definition a row \
             `<path>:<start>-<end> <kind> <qualified name> <signature>` and up to 40 numbered \
             source lines. Shows at most 10 definitions and 8,000 characters, then \
             `[... truncated: ...]`. Use grep for strings, config keys, SQL and other text.",
            json!({
                "name": prop("string", "Symbol name to look up, e.g. Toolbox or Cache::fetch. Taken literally."),
                "kind": prop("string", "Only definitions of this kind, e.g. function, method, struct, class, trait, enum."),
                "path": prop("string", "Only definitions in this directory or file, relative to the repository root.")
            }),
            &["name"],
        ),
        tool_def(
            "find_callers",
            "List the functions and methods that call a function or method, using the code \
             index built for this checkout. `name` must match a definition exactly, case \
             sensitive (qualified names such as Cache::fetch work). Output: a header \
             `[find_callers `<name>`: <count> callers]`, then per caller a row \
             `<path>:<line> <kind> <name>` and up to 5 numbered call-site lines (`[+N more call \
             sites]` when there are more). Shows at most 20 callers and 8,000 characters, then \
             `[... truncated: ...]`. Only direct calls the index resolved are listed: dynamic \
             dispatch (trait objects, callbacks, reflection) may be missed, and type uses and \
             imports are not calls. Use grep as the fallback and to confirm an empty answer.",
            json!({
                "name": prop("string", "Function or method name, e.g. normalize_key or Cache::fetch. Taken literally."),
                "path": prop("string", "Only callers in this directory or file, relative to the repository root.")
            }),
            &["name"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;

    use adus_plugins::backend::{Canned, CodeIndexBackend};
    use adus_plugins::codegraph::{CallerHit, SymbolHit};
    use serde_json::{Value, json};

    use super::*;

    fn workspace(files: &[(&str, &[u8])]) -> Arc<RepoWorkspace> {
        Arc::new(RepoWorkspace::from_files(files))
    }

    fn toolbox(files: &[(&str, &[u8])]) -> Toolbox {
        Toolbox::new(workspace(files))
    }

    async fn ok(tb: &Toolbox, name: &str, args: Value) -> String {
        let out = tb.execute_read_only(name, &args).await;
        assert!(!out.is_error, "{name} {args}: {}", out.content);
        out.content
    }

    async fn err(tb: &Toolbox, name: &str, args: Value) -> String {
        let out = tb.execute_read_only(name, &args).await;
        assert!(out.is_error, "{name} {args} should fail: {}", out.content);
        assert!(out.content.starts_with("Error: "), "{}", out.content);
        out.content
    }

    fn numbered(n: usize) -> String {
        (1..=n).map(|i| format!("line {i}\n")).collect()
    }

    fn headers(content: &str, path: &str) -> usize {
        content.lines().filter(|l| *l == path).count()
    }

    #[tokio::test]
    async fn read_file_path_resolves_dot_paths_and_header_ranges() {
        let tb = toolbox(&[("src/a.rs", b"fn a() {}\n")]);
        let call = |name: &str, path: &str| ToolCall {
            id: "c1".into(),
            name: name.into(),
            arguments: json!({"path": path, "start_line": 3}),
            provider_meta: None,
        };
        assert_eq!(
            tb.read_file_path(&call("read_file", "./src/a.rs")).await,
            Some("src/a.rs".to_owned())
        );
        assert_eq!(tb.read_file_path(&call("grep", "src/a.rs")).await, None);
        assert_eq!(
            tb.read_file_path(&call("read_file", "../src/a.rs")).await,
            None
        );
        assert_eq!(
            parse_read_header_range("[src/a.rs: lines 10-45 of 100]\n10: x"),
            Some((10, 45))
        );
    }

    #[tokio::test]
    async fn read_file_windows_line_range() {
        let body = numbered(10);
        let tb = toolbox(&[("src/a.rs", body.as_bytes())]);
        let out = ok(
            &tb,
            "read_file",
            json!({"path": "src/a.rs", "start_line": 3, "end_line": 5}),
        )
        .await;
        assert_eq!(
            out,
            "[src/a.rs: lines 3-5 of 10]\n3: line 3\n4: line 4\n5: line 5"
        );
        let out = ok(
            &tb,
            "read_file",
            json!({"path": "src/a.rs", "start_line": 8, "end_line": 50}),
        )
        .await;
        assert_eq!(
            out,
            "[src/a.rs: lines 8-10 of 10]\n8: line 8\n9: line 9\n10: line 10"
        );
        let out = ok(&tb, "read_file", json!({"path": "src/a.rs"})).await;
        assert!(
            out.starts_with("[src/a.rs: lines 1-10 of 10]\n1: line 1\n"),
            "{out}"
        );
        assert!(out.ends_with("10: line 10"), "{out}");
    }

    #[tokio::test]
    async fn read_file_normalizes_crlf_and_handles_empty_files() {
        let tb = toolbox(&[("crlf.txt", b"a\r\nb\r\n"), ("empty.txt", b"")]);
        assert_eq!(
            ok(&tb, "read_file", json!({"path": "crlf.txt"})).await,
            "[crlf.txt: lines 1-2 of 2]\n1: a\n2: b"
        );
        assert_eq!(
            ok(&tb, "read_file", json!({"path": "empty.txt"})).await,
            "[empty.txt: lines 0-0 of 0]"
        );
    }

    #[tokio::test]
    async fn read_file_caps_at_200_lines() {
        let body = numbered(300);
        let tb = toolbox(&[("big.txt", body.as_bytes())]);
        let out = ok(&tb, "read_file", json!({"path": "big.txt"})).await;
        assert!(out.starts_with("[big.txt: lines 1-200 of 300]\n"), "{out}");
        assert_eq!(out.lines().count(), 201);
        assert!(out.ends_with("200: line 200"));
        let out = ok(
            &tb,
            "read_file",
            json!({"path": "big.txt", "start_line": 250}),
        )
        .await;
        assert!(
            out.starts_with("[big.txt: lines 250-300 of 300]\n"),
            "{out}"
        );
    }

    #[tokio::test]
    async fn read_file_caps_at_8000_chars() {
        let line = "a".repeat(199);
        let body: String = (0..100).map(|_| format!("{line}\n")).collect();
        let long_line = "b".repeat(20_000);
        let tb = toolbox(&[
            ("wide.txt", body.as_bytes()),
            ("min.js", long_line.as_bytes()),
        ]);

        let out = ok(&tb, "read_file", json!({"path": "wide.txt"})).await;
        assert!(out.chars().count() <= 8_000);
        let header = out.lines().next().unwrap();
        let shown: usize = header
            .trim_start_matches("[wide.txt: lines 1-")
            .trim_end_matches(" of 100]")
            .parse()
            .unwrap();
        assert!(shown > 30 && shown < 100, "{header}");
        assert_eq!(out.lines().count(), shown + 1);
        assert!(out.ends_with(&format!("{shown}: {line}")));

        let out = ok(&tb, "read_file", json!({"path": "min.js"})).await;
        assert!(out.chars().count() <= 8_000);
        assert!(
            out.starts_with("[min.js: lines 1-1 of 1]\n1: bbb"),
            "{}",
            &out[..40]
        );
        assert!(out.ends_with("[line truncated]"));
    }

    #[tokio::test]
    async fn read_file_refuses_binary_large_secret_and_escaping_paths() {
        let large = vec![b'a'; 2 * 1024 * 1024 + 1];
        let tb = toolbox(&[
            ("bin.dat", b"abc\0def"),
            ("large.txt", &large),
            (".env", b"TOKEN=x"),
            ("config/secrets.yml", b"x"),
            (".git/HEAD", b"ref"),
            (".codegraph/codegraph.db", b"x"),
            ("src/a.rs", b"fn a() {}\n"),
        ]);
        assert!(
            err(&tb, "read_file", json!({"path": "bin.dat"}))
                .await
                .contains("binary")
        );
        assert!(
            err(&tb, "read_file", json!({"path": "large.txt"}))
                .await
                .contains("file exceeds 2 MB limit; use grep instead")
        );
        for path in [
            ".env",
            "config/secrets.yml",
            ".git/HEAD",
            ".codegraph/codegraph.db",
            "../outside.txt",
            "/etc/passwd",
            "",
        ] {
            err(&tb, "read_file", json!({"path": path})).await;
        }
        assert!(
            err(&tb, "read_file", json!({"path": "nope.rs"}))
                .await
                .contains("not found")
        );
        assert!(
            err(&tb, "read_file", json!({"path": "src"}))
                .await
                .contains("directory")
        );
        assert!(
            err(
                &tb,
                "read_file",
                json!({"path": "src/a.rs", "start_line": 5})
            )
            .await
            .contains("past the end")
        );
        err(
            &tb,
            "read_file",
            json!({"path": "src/a.rs", "start_line": 3, "end_line": 2}),
        )
        .await;
    }

    #[tokio::test]
    async fn bad_tool_names_and_arguments_are_errors() {
        let tb = toolbox(&[("a.rs", b"x\n")]);
        assert!(
            err(&tb, "write_file", json!({}))
                .await
                .contains("unknown tool")
        );
        assert!(
            err(&tb, "read_file", json!({"path": 5}))
                .await
                .contains("invalid type")
        );
        assert!(
            err(&tb, "read_file", json!({}))
                .await
                .contains("missing field `path`")
        );
        assert!(
            err(&tb, "grep", json!("needle"))
                .await
                .contains("invalid type")
        );
        let raw = json!({"__raw_parse_error": "EOF while parsing an object", "raw": "{\"path\":"});
        for name in ["read_file", "grep", "list_dir", "find_files"] {
            assert!(
                err(&tb, name, raw.clone())
                    .await
                    .contains("EOF while parsing"),
                "{name}"
            );
        }
        // Providers send `null` or `{}` for a call without arguments.
        assert!(ok(&tb, "list_dir", Value::Null).await.contains("a.rs"));
        assert!(ok(&tb, "list_dir", json!({})).await.contains("a.rs"));
    }

    #[tokio::test]
    async fn grep_shows_two_context_lines_and_merges_close_matches() {
        let mut lines: Vec<String> = (1..=20).map(|i| format!("l{i}")).collect();
        lines[4] = "needle five".into();
        let one = lines.join("\n");
        lines[8] = "needle nine".into();
        lines[17] = "needle eighteen".into();
        let three = lines.join("\n");
        let tb = toolbox(&[("src/a.rs", one.as_bytes()), ("src/b.rs", three.as_bytes())]);

        let out = ok(
            &tb,
            "grep",
            json!({"pattern": "needle", "path": "src/a.rs"}),
        )
        .await;
        assert_eq!(out, "src/a.rs\n3- l3\n4- l4\n5> needle five\n6- l6\n7- l7");

        let out = ok(
            &tb,
            "grep",
            json!({"pattern": "needle", "path": "src/b.rs"}),
        )
        .await;
        assert_eq!(headers(&out, "src/b.rs"), 2, "{out}");
        assert!(
            out.contains("5> needle five\n6- l6\n7- l7\n8- l8\n9> needle nine\n10- l10\n11- l11\n")
        );
        assert!(
            out.ends_with("16- l16\n17- l17\n18> needle eighteen\n19- l19\n20- l20"),
            "{out}"
        );
        assert!(!out.contains("12- "));
    }

    #[tokio::test]
    async fn grep_filters_by_path_and_glob_and_case() {
        let tb = toolbox(&[
            ("src/a.rs", b"needle\n"),
            ("src/b.txt", b"needle\n"),
            ("docs/c.rs", b"Needle\n"),
        ]);
        let out = ok(&tb, "grep", json!({"pattern": "needle", "path": "src"})).await;
        assert_eq!(
            headers(&out, "src/a.rs") + headers(&out, "src/b.txt"),
            2,
            "{out}"
        );
        assert!(!out.contains("docs/c.rs"));

        let out = ok(
            &tb,
            "grep",
            json!({"pattern": "(?i)needle", "glob": "*.rs"}),
        )
        .await;
        assert!(
            out.contains("src/a.rs") && out.contains("docs/c.rs"),
            "{out}"
        );
        assert!(!out.contains("src/b.txt"));

        let out = ok(&tb, "grep", json!({"pattern": "NEEDLE", "path": "docs"})).await;
        assert!(out.starts_with("No matches"), "{out}");
        let out = ok(
            &tb,
            "grep",
            json!({"pattern": "NEEDLE", "path": "docs", "case_sensitive": false}),
        )
        .await;
        assert_eq!(out, "docs/c.rs\n1> Needle");

        err(&tb, "grep", json!({"pattern": "needle", "path": "missing"})).await;
        err(&tb, "grep", json!({"pattern": "needle", "glob": "["})).await;
    }

    #[tokio::test]
    async fn grep_skips_gitignored_git_secret_and_binary_files() {
        let tb = toolbox(&[
            (".gitignore", b"build/\n"),
            ("build/out.rs", b"needle\n"),
            (".git/config", b"needle\n"),
            (".codegraph/codegraph.db", b"needle\n"),
            (".env", b"needle\n"),
            ("keys/server.pem", b"needle\n"),
            ("bin.dat", b"needle\0\n"),
            (".github/ci.yml", b"needle\n"),
            ("src/a.rs", b"needle\n"),
        ]);
        let out = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        assert!(out.contains(".github/ci.yml\n1> needle"), "{out}");
        assert!(out.contains("src/a.rs\n1> needle"), "{out}");
        for hidden in [
            "build/",
            ".git/",
            ".codegraph/",
            ".env",
            "server.pem",
            "bin.dat",
        ] {
            assert!(!out.contains(hidden), "{hidden} leaked: {out}");
        }
        let out = ok(&tb, "grep", json!({"pattern": "needle", "glob": ".env"})).await;
        assert!(out.starts_with("No matches"), "{out}");
        err(&tb, "grep", json!({"pattern": "needle", "path": ".env"})).await;
        err(&tb, "grep", json!({"pattern": "needle", "path": ".git"})).await;
        err(
            &tb,
            "grep",
            json!({"pattern": "needle", "path": ".codegraph"}),
        )
        .await;
    }

    #[tokio::test]
    async fn grep_caps_groups_and_chars() {
        let names: Vec<String> = (0..50).map(|i| format!("f{i:02}.rs")).collect();
        let files: Vec<(&str, &[u8])> = names
            .iter()
            .map(|n| (n.as_str(), &b"needle\n"[..]))
            .collect();
        let tb = toolbox(&files);
        let out = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        let groups = out
            .lines()
            .filter(|l| l.starts_with('f') && l.ends_with(".rs"))
            .count();
        assert_eq!(groups, 40, "{out}");
        assert!(out.contains("f39.rs") && !out.contains("f40.rs"));
        assert!(
            out.ends_with(']') && out.contains("[search truncated: "),
            "{out}"
        );

        let wide = format!("{}\n", "needle ".repeat(60)).repeat(30);
        let tb = toolbox(&[("a.txt", wide.as_bytes()), ("b.txt", wide.as_bytes())]);
        let out = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        assert!(out.chars().count() <= 8_000);
        assert!(out.contains("[search truncated: "), "{out}");
    }

    #[tokio::test]
    async fn grep_rejects_bad_empty_and_oversized_regexes() {
        let tb = toolbox(&[("a.rs", b"x\n")]);
        assert!(
            err(&tb, "grep", json!({"pattern": "("}))
                .await
                .contains("regex")
        );
        err(&tb, "grep", json!({"pattern": ""})).await;
        assert!(
            err(&tb, "grep", json!({"pattern": "\\w{1000}{1000}"}))
                .await
                .contains("size limit")
        );
    }

    fn limited(files: &[(&str, &[u8])], time_budget: Duration, line_window: usize) -> Toolbox {
        let mut tb = toolbox(files);
        tb.limits = SearchLimits {
            time_budget,
            line_window,
        };
        tb
    }

    #[tokio::test]
    async fn search_time_budget_cuts_calls_without_caching_them() {
        let files: &[(&str, &[u8])] = &[("src/a.rs", b"needle\n")];
        let cut = limited(files, Duration::ZERO, GREP_LINE_WINDOW);
        assert_eq!(
            ok(&cut, "grep", json!({"pattern": "needle"})).await,
            "[search truncated: time limit reached; narrow the pattern, path or glob]"
        );
        assert_eq!(
            ok(&cut, "find_files", json!({"pattern": "*.rs"})).await,
            "No files match `*.rs`.\n\
             [results truncated: time limit reached; narrow the pattern or path]"
        );
        ok(&cut, "grep", json!({"pattern": "needle"})).await;
        ok(&cut, "find_files", json!({"pattern": "*.rs"})).await;
        assert_eq!(cut.cache.hits(), 0, "a time-cut result is recomputed");

        let full = toolbox(files);
        for _ in 0..2 {
            ok(&full, "grep", json!({"pattern": "needle"})).await;
            ok(&full, "find_files", json!({"pattern": "*.rs"})).await;
        }
        assert_eq!(full.cache.hits(), 2, "a finished search is cached");
    }

    #[tokio::test]
    async fn grep_bounds_slow_regexes_by_the_time_budget() {
        // Pseudo-random a/b lines keep this pattern off the fast regex engines.
        let mut state = 12_345_u32;
        let mut text = String::new();
        for _ in 0..400 {
            for _ in 0..4_000 {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                text.push(if (state >> 16) & 1 == 0 { 'a' } else { 'b' });
            }
            text.push('\n');
        }
        let tb = limited(
            &[("ab.txt", text.as_bytes())],
            Duration::from_millis(50),
            GREP_LINE_WINDOW,
        );
        let started = Instant::now();
        let out = ok(&tb, "grep", json!({"pattern": "a[ab]{300}[c-y]"})).await;
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "{:?}",
            started.elapsed()
        );
        assert!(
            out.ends_with(
                "[search truncated: time limit reached; narrow the pattern, path or glob]"
            ),
            "{out}"
        );
    }

    #[tokio::test]
    async fn grep_matches_only_the_line_window_of_long_lines() {
        // Line 3 is cut inside a two-byte character, which must not panic.
        let text = format!(
            "{}needle\nneedle\na{}\n",
            "x".repeat(1_030),
            "\u{e9}".repeat(600)
        );
        let tb = limited(&[("a.txt", text.as_bytes())], SEARCH_TIME_BUDGET, 1_024);
        let out = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        assert!(out.starts_with("a.txt\n1- xxx"), "{out}");
        assert!(out.contains("\n2> needle\n3- a\u{e9}"), "{out}");
        assert!(!out.contains("1> "), "{out}");
        assert!(
            out.ends_with(
                "[search truncated: 2 line(s) longer than 1 KiB were only searched in their first 1 KiB]"
            ),
            "{out}"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn walks_and_reads_do_not_follow_symlinks_out_of_the_workspace() {
        let outside = tempfile::TempDir::new().unwrap();
        fs::write(outside.path().join("secret.txt"), "needle\n").unwrap();
        let tb = toolbox(&[("src/a.rs", b"x\n")]);
        let root = tb.workspace.root();
        std::os::unix::fs::symlink(outside.path(), root.join("link")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("file-link"))
            .unwrap();
        let out = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        assert!(out.starts_with("No matches"), "{out}");
        assert_eq!(
            ok(&tb, "find_files", json!({"pattern": "**"})).await,
            "src/a.rs"
        );
        err(&tb, "read_file", json!({"path": "file-link"})).await;
        err(&tb, "grep", json!({"pattern": "needle", "path": "link"})).await;
        err(&tb, "list_dir", json!({"path": "link"})).await;
    }

    #[tokio::test]
    async fn list_dir_hides_git_and_secrets_and_sorts() {
        let tb = toolbox(&[
            ("b.rs", b"x"),
            ("a.rs", b"x"),
            ("src/x.rs", b"x"),
            (".env", b"x"),
            (".env.example", b"x"),
            ("key.pem", b"x"),
            (".git/HEAD", b"x"),
            (".codegraph/codegraph.db", b"x"),
            (".github/ci.yml", b"x"),
        ]);
        assert_eq!(
            ok(&tb, "list_dir", json!({})).await,
            "[.: 5 entries]\n.env.example\n.github/\na.rs\nb.rs\nsrc/"
        );
        assert_eq!(
            ok(&tb, "list_dir", json!({"path": "src/"})).await,
            "[src: 1 entry]\nx.rs"
        );
        err(&tb, "list_dir", json!({"path": ".git"})).await;
        err(&tb, "list_dir", json!({"path": ".codegraph"})).await;
        err(&tb, "list_dir", json!({"path": "../"})).await;
        err(&tb, "list_dir", json!({"path": "/"})).await;
        assert!(tb.workspace.resolve_or_root("///").is_err());
        assert!(
            err(&tb, "list_dir", json!({"path": "a.rs"}))
                .await
                .contains("not a directory")
        );
        err(&tb, "list_dir", json!({"path": "missing"})).await;
    }

    #[tokio::test]
    async fn list_dir_and_find_files_cap_at_150_entries() {
        let names: Vec<String> = (0..200).map(|i| format!("d/f{i:03}.rs")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let tb = toolbox(&files);

        let out = ok(&tb, "list_dir", json!({"path": "d"})).await;
        assert!(out.starts_with("[d: 200 entries]\nf000.rs\n"), "{out}");
        assert!(out.contains("f149.rs\n") && !out.contains("f150.rs"));
        assert!(
            out.ends_with("[listing truncated: showing 150 of 200 entries]"),
            "{out}"
        );
        assert!(out.chars().count() <= 4_000);

        let out = ok(&tb, "find_files", json!({"pattern": "*.rs"})).await;
        assert!(out.starts_with("d/f000.rs\n"), "{out}");
        assert_eq!(out.lines().filter(|l| l.starts_with("d/")).count(), 150);
        assert!(out.contains("[results truncated: "), "{out}");
        assert!(out.chars().count() <= 4_000);
    }

    #[tokio::test]
    async fn find_files_matches_relative_paths_and_hides_ignored_git_and_secrets() {
        let tb = toolbox(&[
            (".gitignore", b"build/\n"),
            ("src/a.rs", b"x"),
            ("src/deep/b.rs", b"x"),
            ("c.rs", b"x"),
            ("d.txt", b"x"),
            (".git/x.rs", b"x"),
            (".codegraph/x.rs", b"x"),
            ("keys/id_rsa.rs", b"x"),
            ("build/e.rs", b"x"),
        ]);
        assert_eq!(
            ok(&tb, "find_files", json!({"pattern": "*.rs"})).await,
            "c.rs\nsrc/a.rs\nsrc/deep/b.rs"
        );
        assert_eq!(
            ok(&tb, "find_files", json!({"pattern": "**/b.rs"})).await,
            "src/deep/b.rs"
        );
        assert_eq!(
            ok(&tb, "find_files", json!({"pattern": "*.rs", "path": "src"})).await,
            "src/a.rs\nsrc/deep/b.rs"
        );
        assert!(
            ok(&tb, "find_files", json!({"pattern": "*.go"}))
                .await
                .starts_with("No files match")
        );
        err(&tb, "find_files", json!({"pattern": "["})).await;
        err(&tb, "find_files", json!({"pattern": "*", "path": ".git"})).await;
        err(
            &tb,
            "find_files",
            json!({"pattern": "*", "path": ".codegraph"}),
        )
        .await;
    }

    #[tokio::test]
    async fn cache_answers_repeated_normalized_calls_and_skips_errors() {
        let tb = toolbox(&[("src/a.rs", b"old needle\n")]);
        let file = tb.workspace.root().join("src/a.rs");
        let first = ok(&tb, "read_file", json!({"path": "src/a.rs"})).await;
        let grep = ok(&tb, "grep", json!({"pattern": "needle"})).await;
        fs::write(&file, "new needle\n").unwrap();

        assert_eq!(
            ok(
                &tb,
                "read_file",
                json!({"path": " ./src/a.rs", "start_line": 1})
            )
            .await,
            first
        );
        assert_eq!(
            ok(
                &tb,
                "grep",
                json!({"pattern": "needle", "path": ".", "case_sensitive": true})
            )
            .await,
            grep
        );
        assert_eq!(tb.cache.hits(), 2);
        // A different window is a different key.
        let out = ok(&tb, "read_file", json!({"path": "src/a.rs", "end_line": 1})).await;
        assert!(out.contains("new needle"), "{out}");

        err(&tb, "read_file", json!({"path": "src/b.rs"})).await;
        fs::write(tb.workspace.root().join("src/b.rs"), "b\n").unwrap();
        assert!(
            ok(&tb, "read_file", json!({"path": "src/b.rs"}))
                .await
                .contains("1: b")
        );
        assert_eq!(tb.cache.hits(), 2);
    }

    #[test]
    fn snippet_returns_numbered_window_or_none() {
        let body = numbered(20);
        let ws = workspace(&[
            ("src/a.rs", body.as_bytes()),
            (".env", b"x"),
            ("bin", b"\0"),
        ]);
        assert_eq!(
            read_file_snippet_sync(&ws, "src/a.rs", 10, 2).as_deref(),
            Some(
                "[src/a.rs: lines 8-12 of 20]\n8: line 8\n9: line 9\n10: line 10\n11: line 11\n12: line 12"
            )
        );
        let top = read_file_snippet_sync(&ws, "src/a.rs", 1, 3).unwrap();
        assert!(
            top.starts_with("[src/a.rs: lines 1-4 of 20]\n1: line 1"),
            "{top}"
        );
        for (path, line) in [
            (".env", 1),
            ("bin", 1),
            ("missing.rs", 1),
            ("src/a.rs", 50),
            ("../x", 1),
        ] {
            assert_eq!(read_file_snippet_sync(&ws, path, line, 2), None, "{path}");
        }
    }

    /// Obviously fake credentials in the provider formats.
    const FAKE_AWS_KEY: &str = "AKIAIOSFODNN7EXAMPLE";
    const FAKE_GITHUB_TOKEN: &str = "ghp_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[tokio::test]
    async fn tools_redact_and_cache_secrets_while_verifier_snippet_stays_raw() {
        let body = format!(
            "const REGION = 1;\nconst KEY = \"{FAKE_AWS_KEY}\";\nlet token = \"{FAKE_GITHUB_TOKEN}\";\n"
        );
        let tb = toolbox(&[("src/config.ts", body.as_bytes())]);

        let out = ok(&tb, "read_file", json!({"path": "src/config.ts"})).await;
        assert_eq!(
            out,
            "[src/config.ts: lines 1-3 of 3]\n1: const REGION = 1;\n2: const KEY = \"[REDACTED]\";\n3: let token = \"[REDACTED]\";"
        );
        assert_eq!(tb.redacted_outputs(), 1);

        // Cached entry is already redacted and a normalized repeat hits cache without recounting.
        let entries: Vec<String> = tb.cache.entries.read().unwrap().values().cloned().collect();
        assert_eq!(entries, vec![out.clone()]);
        assert_eq!(
            ok(&tb, "read_file", json!({"path": "./src/config.ts"})).await,
            out
        );
        assert_eq!(tb.cache.hits(), 1);
        assert_eq!(tb.redacted_outputs(), 1);

        // grep masks secrets too.
        let grep_out = ok(&tb, "grep", json!({"pattern": "token"})).await;
        assert!(!grep_out.contains(FAKE_GITHUB_TOKEN), "{grep_out}");
        assert!(
            grep_out.contains("3> let token = \"[REDACTED]\";"),
            "{grep_out}"
        );
        assert_eq!(tb.redacted_outputs(), 2);

        // Verifier snippet bypasses cache and stays unredacted.
        let snippet = tb.read_file_snippet("src/config.ts", 2, 1).await.unwrap();
        assert_eq!(
            snippet,
            format!(
                "[src/config.ts: lines 1-3 of 3]\n1: const REGION = 1;\n2: const KEY = \"{FAKE_AWS_KEY}\";\n3: let token = \"{FAKE_GITHUB_TOKEN}\";"
            )
        );
        assert_eq!(tb.cache.hits(), 1);
    }

    fn assert_portable_schema(schema: &Value) {
        const ALLOWED: &[&str] = &[
            "type",
            "properties",
            "required",
            "description",
            "items",
            "enum",
        ];
        let map = schema.as_object().unwrap();
        for (key, value) in map {
            assert!(ALLOWED.contains(&key.as_str()), "schema key {key}");
            if key == "properties" {
                for prop in value.as_object().unwrap().values() {
                    assert_portable_schema(prop);
                }
            }
            if key == "items" {
                assert_portable_schema(value);
            }
        }
    }

    #[test]
    fn tool_defs_are_named_and_portable() {
        let tb = toolbox(&[]);
        let names: Vec<String> = tb
            .read_only_tool_defs()
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(names, ["read_file", "grep", "list_dir", "find_files"]);
        for def in tb.read_only_tool_defs() {
            assert_eq!(def.parameters["type"], "object", "{}", def.name);
            assert!(def.parameters["properties"].is_object());
            // Omitted or non-empty: an empty `required` is not known to be accepted by Gemini.
            if let Some(required) = def.parameters.get("required") {
                let names = required.as_array().unwrap();
                assert!(!names.is_empty(), "{} has an empty required", def.name);
            }
            assert!(!def.description.is_empty());
            assert_portable_schema(&def.parameters);
        }
    }

    #[tokio::test]
    async fn read_head_file_capped_numbers_redacts_and_skips_oversized() {
        let small = format!("fn main() {{}}\nconst KEY = \"{FAKE_AWS_KEY}\";\n");
        let many_lines = numbered(601);
        let long_line = "x".repeat(30_001);
        let tb = toolbox(&[
            ("src/small.rs", small.as_bytes()),
            ("src/many.rs", many_lines.as_bytes()),
            ("src/long.rs", long_line.as_bytes()),
            ("src/empty.rs", b""),
            ("src/blob.bin", b"\0\x01binary"),
        ]);

        assert_eq!(
            tb.read_head_file_capped("src/small.rs", 600, 30_000)
                .await
                .as_deref(),
            Some("1: fn main() {}\n2: const KEY = \"[REDACTED]\";")
        );
        assert_eq!(tb.redacted_outputs(), 1, "the masked secret is counted");
        // The limits are inclusive.
        assert_eq!(
            tb.read_head_file_capped("src/many.rs", 601, 30_000)
                .await
                .map(|text| text.lines().count()),
            Some(601)
        );
        for skipped in [
            "src/many.rs",
            "src/long.rs",
            "src/empty.rs",
            "src/blob.bin",
            "src/gone.rs",
            "../etc/passwd",
        ] {
            assert_eq!(
                tb.read_head_file_capped(skipped, 600, 30_000).await,
                None,
                "{skipped}"
            );
        }
    }

    fn symbol(name: &str, qualified: &str, kind: &str, path: &str, lines: (u32, u32)) -> SymbolHit {
        SymbolHit {
            name: name.into(),
            qualified_name: qualified.into(),
            kind: kind.into(),
            path: path.into(),
            start_line: lines.0,
            end_line: lines.1,
            signature: None,
        }
    }

    fn caller(name: &str, path: &str, start_line: u32, lines: &[u32]) -> CallerHit {
        CallerHit {
            name: name.into(),
            kind: "function".into(),
            path: path.into(),
            start_line,
            lines: lines.to_vec(),
        }
    }

    const NO_WAIT: Duration = Duration::from_millis(100);

    /// A toolbox over `files` whose code index answers with `canned`.
    async fn indexed(files: &[(&str, &[u8])], canned: Canned, wait: Duration) -> Toolbox {
        let ws = workspace(files);
        let index = CodeIndex::start_with(
            CodeIndexBackend::Canned(canned),
            Arc::clone(&ws),
            Duration::from_secs(60),
            wait,
        )
        .await;
        Toolbox::new(ws).with_code_index(index)
    }

    #[tokio::test]
    async fn defs_include_index_tools_only_with_index() {
        let plain = toolbox(&[]);
        assert_eq!(plain.read_only_tool_defs().len(), 4);
        assert!(!plain.has_code_index());
        // Without an index the names are unknown, so a stray call fails cleanly.
        err(&plain, "find_symbol", json!({"name": "x"})).await;

        let with_index = indexed(&[], Canned::default(), NO_WAIT).await;
        assert!(with_index.has_code_index());
        let names: Vec<String> = with_index
            .read_only_tool_defs()
            .into_iter()
            .map(|d| d.name)
            .collect();
        assert_eq!(
            names,
            [
                "read_file",
                "grep",
                "list_dir",
                "find_files",
                "find_symbol",
                "find_callers"
            ]
        );
        for def in &with_index.read_only_tool_defs()[4..] {
            assert_portable_schema(&def.parameters);
            assert_eq!(def.parameters["required"], json!(["name"]), "{}", def.name);
        }
    }

    #[tokio::test]
    async fn search_requirements_only_on_the_requirements_toolbox() {
        let plain = toolbox(&[]);
        let req = Requirements {
            brief: String::new(),
            full: vec![adus_git::RequirementDoc {
                kind: adus_git::RequirementKind::File,
                title: "PRD".into(),
                url: None,
                text: "# Checkout\nGuests may skip login.".into(),
            }],
        };
        let searching = plain.with_requirements(Arc::new(req));
        err(&plain, "search_requirements", json!({"query": "guests"})).await;
        assert!(
            !plain
                .read_only_tool_defs()
                .iter()
                .any(|d| d.name == "search_requirements")
        );

        let defs = searching.read_only_tool_defs();
        let search = defs.last().unwrap();
        assert_eq!(search.name, "search_requirements");
        assert_eq!(
            search.description,
            "Search the full text of the linked work items, stories and PRD files; returns the \
             best-matching sections."
        );
        assert_portable_schema(&search.parameters);
        assert_eq!(search.parameters["required"], json!(["query"]));
        let found = ok(
            &searching,
            "search_requirements",
            json!({"query": "guests"}),
        )
        .await;
        assert!(found.contains("Guests may skip login."), "{found}");
        err(&searching, "search_requirements", json!({})).await;
        // The repository tools still work on the shared workspace.
        ok(&searching, "list_dir", json!({})).await;
    }

    #[tokio::test]
    async fn find_symbol_lists_exact_matches_first_with_capped_excerpt() {
        let body = numbered(60);
        let canned = Canned {
            symbols: vec![
                symbol("toolbox", "toolbox", "function", "src/a.rs", (1, 2)),
                symbol("toolbox", "toolbox", "function", "src/a.rs", (3, 4)),
                symbol("Toolbox", "Toolbox", "struct", "src/a.rs", (10, 59)),
            ],
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", body.as_bytes())], canned, NO_WAIT).await;
        let out = ok(&tb, "find_symbol", json!({"name": "Toolbox"})).await;
        assert!(
            out.starts_with("[find_symbol `Toolbox`: 3 definitions]\nsrc/a.rs:10-59 struct Toolbox\n10: line 10\n"),
            "{out}"
        );
        let struct_at = out.find("struct Toolbox").unwrap();
        let first_fn_at = out.find("function toolbox").unwrap();
        assert!(struct_at < first_fn_at, "{out}");
        // 50 lines of the struct, 40 shown; the rest is pointed at read_file.
        assert!(
            out.contains("49: line 49\n[... truncated: 10 more lines;"),
            "{out}"
        );
        assert!(!out.contains("50: line 50"), "{out}");
        assert!(
            out.contains("src/a.rs:1-2 function toolbox\n1: line 1\n2: line 2\n"),
            "{out}"
        );
    }

    #[tokio::test]
    async fn find_symbol_filters_by_kind_and_path_and_clamps_the_end_line() {
        let canned = Canned {
            symbols: vec![
                symbol("run", "A::run", "method", "src/a.rs", (1, 3)),
                symbol("run", "run", "function", "lib/b.rs", (1, 4)),
            ],
            ..Canned::default()
        };
        let tb = indexed(
            &[("src/a.rs", b"one\ntwo\nthree\n"), ("lib/b.rs", b"x\n")],
            canned,
            NO_WAIT,
        )
        .await;
        let out = ok(
            &tb,
            "find_symbol",
            json!({"name": "run", "kind": "Function"}),
        )
        .await;
        // The end line (4) is one past the file's last line (1).
        assert_eq!(
            out,
            "[find_symbol `run`: 1 definition]\nlib/b.rs:1-1 function run\n1: x"
        );
        let out = ok(&tb, "find_symbol", json!({"name": "run", "path": "./src/"})).await;
        assert_eq!(
            out,
            "[find_symbol `run`: 1 definition]\nsrc/a.rs:1-3 method A::run\n1: one\n2: two\n3: three"
        );
        let out = ok(&tb, "find_symbol", json!({"name": "run", "kind": "trait"})).await;
        assert!(out.starts_with("No definitions of `run`"), "{out}");
    }

    #[tokio::test]
    async fn find_callers_lists_call_lines_and_counts_the_rest() {
        let body = numbered(30);
        let canned = Canned {
            callers: vec![
                caller("lookup", "src/a.rs", 5, &[9, 6]),
                caller("busy", "src/a.rs", 20, &[21, 22, 23, 24, 25, 26, 27]),
            ],
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", body.as_bytes())], canned, NO_WAIT).await;
        let out = ok(&tb, "find_callers", json!({"name": "normalize_key"})).await;
        assert_eq!(
            out,
            "[find_callers `normalize_key`: 2 callers]\n\
             src/a.rs:5 function lookup\n6: line 6\n9: line 9\n\
             src/a.rs:20 function busy\n21: line 21\n22: line 22\n23: line 23\n24: line 24\n25: line 25\n[+2 more call sites]"
        );
        let out = ok(
            &tb,
            "find_callers",
            json!({"name": "normalize_key", "path": "lib"}),
        )
        .await;
        assert!(out.starts_with("No callers of `normalize_key`"), "{out}");
    }

    #[tokio::test]
    async fn find_callers_says_when_the_index_list_was_cut() {
        // The index's 20-row limit also counts rows Adus drops, so only its `truncated` flag
        // says whether the list was cut, never the number of rows kept.
        let callers = |n: usize| -> Vec<CallerHit> {
            (0..n)
                .map(|i| {
                    let dir = if i < 2 { "lib" } else { "src" };
                    caller(&format!("f{i}"), &format!("{dir}/a.rs"), 1, &[1])
                })
                .collect()
        };
        let files: &[(&str, &[u8])] = &[
            (
                "src/a.rs", b"x
",
            ),
            (
                "lib/a.rs", b"x
",
            ),
        ];
        let capped_note =
            "[the index lists at most 20 callers; more may exist; use grep to see all]";

        // Cut, but fewer than 20 rows survived the filtering.
        let cut = indexed(
            files,
            Canned {
                callers: callers(5),
                callers_truncated: true,
                ..Canned::default()
            },
            NO_WAIT,
        )
        .await;
        let out = ok(&cut, "find_callers", json!({"name": "x"})).await;
        assert!(out.starts_with("[find_callers `x`: 5 callers]"), "{out}");
        assert!(out.ends_with(capped_note), "{out}");

        // A path filter runs on that cut list, and the answer says so.
        let out = ok(&cut, "find_callers", json!({"name": "x", "path": "lib"})).await;
        assert!(out.starts_with("[find_callers `x`: 2 callers]"), "{out}");
        assert!(
            out.ends_with(
                "[path filter applied to the index's first 20 callers; others may exist; use grep]"
            ),
            "{out}"
        );
        let out = ok(&cut, "find_callers", json!({"name": "x", "path": "docs"})).await;
        assert_eq!(
            out,
            "No callers of `x` under `docs` among the first 20 callers the code index lists; others may exist. Use grep to confirm."
        );

        // Twenty rows that the index did not cut are a complete list.
        let whole = indexed(
            files,
            Canned {
                callers: callers(20),
                ..Canned::default()
            },
            NO_WAIT,
        )
        .await;
        let out = ok(&whole, "find_callers", json!({"name": "x"})).await;
        assert!(out.starts_with("[find_callers `x`: 20 callers]"), "{out}");
        assert!(!out.contains("may exist"), "{out}");
        let out = ok(&whole, "find_callers", json!({"name": "x", "path": "docs"})).await;
        assert!(
            out.starts_with("No callers of `x` found by the code index."),
            "{out}"
        );
    }

    #[tokio::test]
    async fn index_names_and_kinds_are_clipped() {
        let huge = "n".repeat(5_000);
        let def = symbol(&huge, &huge, &huge, "src/a.rs", (1, 1));
        let mut call = caller(&huge, "src/a.rs", 1, &[1]);
        call.kind = huge.clone();
        let canned = Canned {
            symbols: vec![def],
            callers: vec![call],
            ..Canned::default()
        };
        let tb = indexed(
            &[(
                "src/a.rs", b"x
",
            )],
            canned,
            NO_WAIT,
        )
        .await;
        for (tool, shown) in [
            ("find_symbol", "1 definition"),
            ("find_callers", "1 caller"),
        ] {
            let out = ok(&tb, tool, json!({"name": "n"})).await;
            assert!(out.contains(shown), "{out}");
            assert!(!out.contains("showing 0"), "{out}");
            assert!(out.chars().count() < 1_500, "{} chars", out.chars().count());
        }
    }

    #[tokio::test]
    async fn find_callers_matches_literal_names() {
        let canned = Canned {
            callers: vec![caller("lookup", "src/a.rs", 1, &[1])],
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", b"x\n")], canned, NO_WAIT).await;
        for name in ["-x", "a.b(", "x|y"] {
            let out = ok(&tb, "find_callers", json!({"name": name})).await;
            assert!(
                out.starts_with(&format!("[find_callers `{name}`: 1 caller]")),
                "{out}"
            );
        }
        for bad in ["", "   ", "\t\n"] {
            let out = err(&tb, "find_callers", json!({"name": bad})).await;
            assert!(out.contains("name must not be empty"), "{out}");
            err(&tb, "find_symbol", json!({"name": bad})).await;
        }
        let huge = "n".repeat(5_000);
        assert!(
            err(&tb, "find_callers", json!({"name": huge}))
                .await
                .contains("longer than 200")
        );
        err(&tb, "find_symbol", json!({})).await;
    }

    #[tokio::test]
    async fn code_index_drops_unsafe_paths() {
        let canned = Canned {
            symbols: vec![
                symbol("a", "a", "function", "../x.rs", (1, 1)),
                symbol("a", "a", "function", ".env", (1, 1)),
                symbol("a", "a", "function", ".git/config", (1, 1)),
                symbol("a", "a", "function", ".codegraph/db", (1, 1)),
                symbol("a", "a", "function", "/etc/passwd", (1, 1)),
                symbol("a", "a", "function", "gone.rs", (1, 1)),
                symbol("a", "a", "function", "src/ok.rs", (1, 1)),
            ],
            callers: vec![
                caller("c", "../x.rs", 1, &[1]),
                caller("c", ".env", 1, &[1]),
                caller("c", ".git/config", 1, &[1]),
                caller("c", ".codegraph/db", 1, &[1]),
                caller("c", "src/ok.rs", 1, &[1]),
            ],
            ..Canned::default()
        };
        let tb = indexed(
            &[
                (".env", b"TOKEN=abc\n"),
                (".git/config", b"url = x\n"),
                (".codegraph/db", b"binary\n"),
                ("src/ok.rs", b"fn ok() {}\n"),
            ],
            canned,
            NO_WAIT,
        )
        .await;
        let out = ok(&tb, "find_symbol", json!({"name": "a"})).await;
        assert_eq!(
            out,
            "[find_symbol `a`: 1 definition]\nsrc/ok.rs:1-1 function a\n1: fn ok() {}"
        );
        let out = ok(&tb, "find_callers", json!({"name": "a"})).await;
        assert_eq!(
            out,
            "[find_callers `a`: 1 caller]\nsrc/ok.rs:1 function c\n1: fn ok() {}"
        );
    }

    #[tokio::test]
    async fn find_symbol_waits_then_reports_not_ready() {
        let canned = Canned {
            symbols: vec![symbol("a", "a", "function", "src/a.rs", (1, 1))],
            index_delay: Duration::from_secs(60),
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", b"x\n")], canned, Duration::from_millis(50)).await;
        let started = Instant::now();
        let out = ok(&tb, "find_symbol", json!({"name": "a"})).await;
        assert_eq!(
            out,
            "The code index is still being built; use grep or find_files for now."
        );
        assert!(started.elapsed() >= Duration::from_millis(50));
        let out = ok(&tb, "find_callers", json!({"name": "a"})).await;
        assert!(
            out.starts_with("The code index is still being built"),
            "{out}"
        );
        assert_eq!(tb.cache.hits(), 0, "a not-ready answer is not cached");
    }

    #[tokio::test]
    async fn find_symbol_waits_for_an_index_that_finishes_in_time() {
        let canned = Canned {
            symbols: vec![symbol("a", "a", "function", "src/a.rs", (1, 1))],
            index_delay: Duration::from_millis(100),
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", b"x\n")], canned, Duration::from_secs(30)).await;
        let out = ok(&tb, "find_symbol", json!({"name": "a"})).await;
        assert!(out.starts_with("[find_symbol `a`: 1 definition]"), "{out}");
    }

    #[tokio::test]
    async fn find_symbol_reports_unavailable_after_failure_and_timeout() {
        let failed = Canned {
            index_result: Err("boom at /secret/path".into()),
            ..Canned::default()
        };
        let tb = indexed(&[], failed, NO_WAIT).await;
        for (name, args) in [
            ("find_symbol", json!({"name": "a"})),
            ("find_callers", json!({"name": "a"})),
        ] {
            let out = ok(&tb, name, args).await;
            assert_eq!(
                out,
                "The code index is unavailable for this review; use grep."
            );
        }

        // A build slower than its time cap is unavailable too, not "still building".
        let ws = workspace(&[]);
        let slow = Canned {
            index_delay: Duration::from_secs(60),
            ..Canned::default()
        };
        let index = CodeIndex::start_with(
            CodeIndexBackend::Canned(slow),
            Arc::clone(&ws),
            Duration::from_millis(50),
            Duration::from_secs(30),
        )
        .await;
        let tb = Toolbox::new(ws).with_code_index(index);
        let out = ok(&tb, "find_symbol", json!({"name": "a"})).await;
        assert!(out.starts_with("The code index is unavailable"), "{out}");
    }

    #[tokio::test]
    async fn index_output_is_redacted_and_cached() {
        let body = format!("fn a() {{\n    let key = \"{FAKE_AWS_KEY}\";\n}}\n");
        let canned = Canned {
            symbols: vec![symbol("a", "a", "function", "src/a.rs", (1, 3))],
            callers: vec![caller("c", "src/a.rs", 1, &[2])],
            ..Canned::default()
        };
        let tb = indexed(&[("src/a.rs", body.as_bytes())], canned, NO_WAIT).await;
        let first = ok(&tb, "find_symbol", json!({"name": "a"})).await;
        assert!(
            first.contains("2:     let key = \"[REDACTED]\";"),
            "{first}"
        );
        assert!(!first.contains(FAKE_AWS_KEY), "{first}");
        assert_eq!(tb.redacted_outputs(), 1);
        assert_eq!(tb.cache.hits(), 0);

        // Same call with the same normalized arguments: answered from the cache.
        let again = ok(&tb, "find_symbol", json!({"name": " a ", "path": "./"})).await;
        assert_eq!(again, first);
        assert_eq!(tb.cache.hits(), 1);
        assert_eq!(tb.redacted_outputs(), 1);

        let callers = ok(&tb, "find_callers", json!({"name": "a"})).await;
        assert!(
            callers.contains("2: let key = \"[REDACTED]\";"),
            "{callers}"
        );
        assert!(!callers.contains(FAKE_AWS_KEY), "{callers}");
    }
}
