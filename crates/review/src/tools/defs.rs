//! The tool definitions the model is given. Their text and key order are part of the prompt.

use std::sync::LazyLock;

use adus_llm::ToolDef;
use serde_json::{Value, json};

pub(super) static READ_ONLY_DEFS: LazyLock<Vec<ToolDef>> = LazyLock::new(read_only_defs);

pub(super) static READ_ONLY_DEFS_WITH_INDEX: LazyLock<Vec<ToolDef>> = LazyLock::new(|| {
    let mut defs = read_only_defs();
    defs.extend(index_defs());
    defs
});

pub(super) const SEARCH_REQUIREMENTS: &str = "search_requirements";

pub(super) static SEARCH_REQUIREMENTS_DEF: LazyLock<ToolDef> = LazyLock::new(|| {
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
