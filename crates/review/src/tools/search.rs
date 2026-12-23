//! Walking the workspace: `grep`, `list_dir` and `find_files`, each with its caps and the shared
//! time budget.

use std::fmt::Write as _;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use globset::{Glob, GlobMatcher};
use ignore::WalkBuilder;
use regex::{Regex, RegexBuilder};

use super::{
    Capped, GREP_MAX_LINE_CHARS, MAX_ECHO_CHARS, NOTE_RESERVE_CHARS, ToolError, excerpt, read_text,
};
use crate::workspace::{RepoPath, RepoWorkspace, is_secret_path};

const GREP_MAX_GROUPS: usize = 40;

const GREP_MAX_CHARS: usize = 8_000;

const GREP_CONTEXT_LINES: usize = 2;

const GREP_MAX_FILES: usize = 20_000;

const REGEX_SIZE_LIMIT: usize = 10 * 1024 * 1024;

const LIST_MAX_ENTRIES: usize = 150;

const LIST_MAX_CHARS: usize = 4_000;

/// Wall-clock budget of one `grep` or `find_files` call. The 10 MB regex size limit bounds
/// memory, not time: a large pattern can push the regex engine to its slow O(pattern × text)
/// path, so the walk and the line loop stop when this runs out.
pub(super) const SEARCH_TIME_BUDGET: Duration = Duration::from_secs(10);

/// `grep` matches only this many leading bytes of a line, bounding the cost of the one regex
/// call a deadline check cannot interrupt.
pub(super) const GREP_LINE_WINDOW: usize = 64 * 1024;

/// Time and per-line bounds of the search tools. Fields so tests can shrink them.
#[derive(Debug, Clone, Copy)]
pub(super) struct SearchLimits {
    pub(super) time_budget: Duration,
    pub(super) line_window: usize,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            time_budget: SEARCH_TIME_BUDGET,
            line_window: GREP_LINE_WINDOW,
        }
    }
}

/// The text of a read-only call, and whether the search time budget cut it short.
pub(super) struct ToolText {
    pub(super) text: String,
    pub(super) time_cut: bool,
}

impl ToolText {
    pub(super) fn complete(text: String) -> Self {
        Self {
            text,
            time_cut: false,
        }
    }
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

pub(super) fn grep(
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

pub(super) fn list_dir(dir: &RepoPath) -> Result<String, ToolError> {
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

pub(super) fn find_files(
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
