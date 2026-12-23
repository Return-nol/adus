//! Findings a Finder pass wrote as prose instead of submitting: spotting them, and recovering them
//! with one call to the fast model.

use adus_core::types::normalize_path;
use adus_llm::ReasoningEffort;
use tokio::time::Instant;

use super::{FinderLlm, SubmitFindings};
use crate::finding::Suggestion;
use crate::parse::parse_suggestions;
use crate::text::wrap;

/// Shortest review log or reply text that may hold findings written as prose.
const PROSE_MIN_CHARS: usize = 80;

/// Signal groups (defect words, action words, file/line references) prose must match.
const PROSE_MIN_SIGNAL_GROUPS: usize = 2;

/// Output cap of the prose recovery call.
const PROSE_RECOVERY_MAX_TOKENS: u32 = 2_048;

/// Prose recovery runs on the fast model at this effort (spec §2).
const PROSE_RECOVERY_EFFORT: ReasoningEffort = ReasoningEffort::Medium;

/// Word stems that name a defect.
const DEFECT_STEMS: &[&str] = &[
    "bug",
    "crash",
    "panic",
    "error",
    "fail",
    "broken",
    "wrong",
    "incorrect",
    "leak",
    "race",
    "overflow",
    "deadlock",
    "vulnerab",
    "inject",
    "unsafe",
    "null",
    "missing",
    "regress",
];

/// Words that ask for a change.
const ACTION_WORDS: &[&str] = &[
    "should", "must", "fix", "instead", "replace", "ensure", "avoid", "guard", "handle", "validate",
];

const PROSE_RECOVERY_SYSTEM: &str = "You turn a code reviewer's free-text notes into structured findings. You do not review code yourself, and you never add a defect the notes do not state.";

const PROSE_RECOVERY_TASK: &str = "The notes in <reviewer_notes> describe defects in prose instead of submitting them. Extract every concrete defect the notes report as real; leave out suspicions they rule out or call safe. Answer with only a JSON array. Each element is an object with `file` (one of the paths in <batch_files>, written exactly as there), `line` (the new-file line number the notes give), `category` (\"bug\", \"security\", \"performance\" or \"repo_instruction\"), `body` (what triggers the defect, what goes wrong and where, in the notes' own terms), and optional `precedent` (the non-negative integer `[index]` from <memories> if the notes cite a matching exception or fix pattern). Skip a defect whose file is not in <batch_files> or whose line the notes do not give. Answer [] when the notes report no defect.";

/// Whether `text` may describe findings in prose: at least [`PROSE_MIN_CHARS`] characters
/// that match at least [`PROSE_MIN_SIGNAL_GROUPS`] of defect words, action words and a
/// file/line reference (`src/a.rs:12`, `line 12`).
pub(super) fn looks_like_findings(text: &str) -> bool {
    if text.trim().chars().count() < PROSE_MIN_CHARS {
        return false;
    }
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    let defect = words
        .iter()
        .any(|word| DEFECT_STEMS.iter().any(|stem| word.starts_with(stem)));
    let action = words.iter().any(|word| ACTION_WORDS.contains(word));
    let reference = has_file_line_reference(&lower);
    [defect, action, reference]
        .into_iter()
        .filter(|&signal| signal)
        .count()
        >= PROSE_MIN_SIGNAL_GROUPS
}

/// A `path.ext:12` / `dir/file:12` token, or `line 12` / `lines 12-14`.
fn has_file_line_reference(lower: &str) -> bool {
    let tokens: Vec<&str> = lower
        .split_whitespace()
        .map(|token| token.trim_matches(|c: char| "`'\"()[]{},;".contains(c)))
        .collect();
    let path_line = tokens.iter().any(|token| {
        token.split_once(':').is_some_and(|(path, rest)| {
            !path.is_empty()
                && (path.contains('.') || path.contains('/'))
                && rest.starts_with(|c: char| c.is_ascii_digit())
        })
    });
    let line_word = tokens.windows(2).any(|pair| {
        matches!(pair[0], "line" | "lines") && pair[1].starts_with(|c: char| c.is_ascii_digit())
    });
    path_line || line_word
}

/// One call to the fast model at [`PROSE_RECOVERY_EFFORT`] that turns `prose` into lean
/// findings, keeping only those on a file of the batch. Any failure (chat error, no JSON
/// array, the Finder deadline) recovers nothing.
pub(super) async fn recover_prose_findings(
    llm: FinderLlm<'_>,
    submit: &SubmitFindings<'_>,
    prose: &str,
    deadline: Instant,
) -> Vec<Suggestion> {
    let mut files: Vec<&str> = submit.allowed.keys().map(String::as_str).collect();
    files.sort_unstable();
    let prompt = format!(
        "{}\n\n{}\n\n{PROSE_RECOVERY_TASK}",
        wrap("batch_files", &files.join("\n")),
        wrap("reviewer_notes", prose),
    );
    let call = llm.primary.with_model(llm.fast_model).single_turn(
        "prose_recovery",
        PROSE_RECOVERY_SYSTEM,
        Some(PROSE_RECOVERY_EFFORT),
        prompt,
        PROSE_RECOVERY_MAX_TOKENS,
    );
    let text = match tokio::time::timeout_at(deadline, call).await {
        Ok(Ok(text)) => text,
        Ok(Err(err)) => {
            tracing::warn!(error = %err, "finder prose recovery failed");
            return Vec::new();
        }
        Err(_elapsed) => {
            tracing::warn!("finder prose recovery cut by the deadline");
            return Vec::new();
        }
    };
    let Ok(found) = parse_suggestions(&text) else {
        tracing::debug!("finder prose recovery answer has no JSON array");
        return Vec::new();
    };
    let in_batch = found
        .into_iter()
        .filter(|s| submit.allowed.contains_key(&normalize_path(&s.file)))
        .collect();
    submit.with_default_category(in_batch)
}
