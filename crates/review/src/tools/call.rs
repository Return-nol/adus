//! Parsing a tool call: the arguments the model sent, checked, with defaults applied and paths
//! resolved into the key the cache uses.

use std::sync::LazyLock;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::{CacheKey, MAX_ECHO_CHARS, READ_MAX_LINES, ToolError, excerpt};
use crate::code_index::SymbolQuery;
use crate::workspace::{RepoPath, RepoWorkspace};

/// Longest symbol name `find_symbol` and `find_callers` pass to the index.
const MAX_SYMBOL_NAME_CHARS: usize = 200;

#[derive(Deserialize)]
pub(super) struct ReadFileArgs {
    pub(super) path: String,
    pub(super) start_line: Option<u32>,
    pub(super) end_line: Option<u32>,
}

#[derive(Deserialize)]
pub(super) struct GrepArgs {
    pattern: String,
    path: Option<String>,
    glob: Option<String>,
    case_sensitive: Option<bool>,
}

#[derive(Default, Deserialize)]
pub(super) struct ListDirArgs {
    path: Option<String>,
}

#[derive(Deserialize)]
pub(super) struct FindFilesArgs {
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

#[derive(Deserialize)]
pub(super) struct SearchRequirementsArgs {
    pub(super) query: String,
}

/// A parsed read-only tool call.
pub(super) enum ReadOnlyCall {
    ReadFile(ReadFileArgs),
    Grep(GrepArgs),
    ListDir(ListDirArgs),
    FindFiles(FindFilesArgs),
}

impl ReadOnlyCall {
    pub(super) fn parse(name: &str, args: &Value) -> Result<Self, ToolError> {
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
    pub(super) fn normalize(&self, ws: &RepoWorkspace) -> Result<(CacheKey, RepoPath), ToolError> {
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

/// A parsed `find_symbol` or `find_callers` call with normalized arguments.
pub(super) enum IndexCall {
    Symbol(SymbolQuery),
    Callers { name: String, path: Option<String> },
}

impl IndexCall {
    /// `None` for any other tool name.
    pub(super) fn parse(name: &str, args: &Value) -> Option<Result<Self, ToolError>> {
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

    pub(super) fn key(&self) -> CacheKey {
        match self {
            Self::Symbol(query) => CacheKey::FindSymbol(query.clone()),
            Self::Callers { name, path } => CacheKey::FindCallers {
                name: name.clone(),
                path: path.clone(),
            },
        }
    }
}

/// `args` as a JSON value the tools can deserialize: `null` becomes `{}`, and the shape OpenAI
/// hands back for arguments it could not parse (see `adus_llm`) is an error.
pub(super) fn usable_args(args: &Value) -> Result<&Value, ToolError> {
    static EMPTY: LazyLock<Value> = LazyLock::new(|| json!({}));
    if let Some(reason) = args.get("__raw_parse_error") {
        let reason = reason.as_str().unwrap_or("malformed arguments");
        return Err(ToolError::UnparsableArgs(excerpt(reason, MAX_ECHO_CHARS)));
    }
    Ok(if args.is_null() { &EMPTY } else { args })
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

pub(super) fn parse_args<T: DeserializeOwned>(
    tool: &'static str,
    args: &Value,
) -> Result<T, ToolError> {
    T::deserialize(args).map_err(|e| ToolError::InvalidArgs {
        tool,
        message: e.to_string(),
    })
}
