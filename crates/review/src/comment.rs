//! What Adus posts on a pull request: the comment envelope, inline findings with their precedent
//! note, and the review summary.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use adus_core::types::Severity;
use adus_db::memories::{Memory, MemoryKind};

use crate::finding::Suggestion;
use crate::prompt::SkipReason;
use crate::text::truncate_with_marker;

pub(crate) use adus_core::types::ADUDU_MARKER as MARKER;

/// Label yang terlihat di setiap komentar Adus.
pub(crate) const REPLY_LABEL: &str = "🤖 **Adudu**";

/// Satu-satunya cara membangun isi komentar Adus: MARKER selalu di baris pertama, lalu label.
pub(crate) fn adus_body(label: &str, text: &str) -> String {
    if text.is_empty() {
        format!("{MARKER}\n{label}")
    } else {
        format!("{MARKER}\n{label}\n\n{text}")
    }
}

/// What the summary comment reports beside the findings, collected while a review runs.
#[derive(Debug, Default)]
pub(crate) struct ReviewNotes {
    /// Files not reviewed, with the reason.
    pub skipped: Vec<(String, SkipReason)>,
    /// Degradations of this run (e.g. a fallback to the diff only), in the order they are shown.
    pub warnings: Vec<String>,
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Info => "ℹ️ Info",
        Severity::Warning => "⚠️ Warning",
        Severity::Critical => "🚨 Critical",
    }
}

/// Most characters of a title derived from a finding's body, the ellipsis included.
const FALLBACK_TITLE_CHARS: usize = 100;

/// The title of a finding that enrichment gave none: the first sentence of `body`'s first line
/// (up to a `.`, `!` or `?` followed by whitespace or the line end), at most
/// [`FALLBACK_TITLE_CHARS`] characters (a longer one is cut and ends with `…`).
pub(crate) fn first_sentence_title(body: &str) -> String {
    let line = body.trim().lines().next().unwrap_or("");
    let end = line
        .match_indices(['.', '!', '?'])
        .map(|(at, _)| at + 1)
        .find(|&end| line[end..].is_empty() || line[end..].starts_with(char::is_whitespace))
        .unwrap_or(line.len());
    let sentence = line[..end].trim();
    if sentence.chars().count() <= FALLBACK_TITLE_CHARS {
        return sentence.to_string();
    }
    truncate_with_marker(sentence, FALLBACK_TITLE_CHARS - 1, "…").into_owned()
}

/// Applies an `Exception` or `FixPattern` precedent cited by `s.precedent` (`Convention` or
/// out-of-range indices are ignored).
pub(crate) fn apply_precedent(s: &mut Suggestion, memories: &[Memory]) {
    let Some(mem) = s.precedent.and_then(|idx| memories.get(idx)) else {
        return;
    };
    let (pr_number, raw_url) = match mem.evidence.first() {
        Some(ev) => (ev.pr_number, Some(ev.url.as_str())),
        None => (None, mem.source_url.as_deref()),
    };
    let url = raw_url.filter(|u| u.starts_with("http://") || u.starts_with("https://"));
    let pr_part = pr_number
        .map(|n| format!(" in PR #{n}"))
        .unwrap_or_default();
    let link_part = url.map(|u| format!(" ([link]({u}))")).unwrap_or_default();

    let note = match mem.kind {
        MemoryKind::Convention => return,
        MemoryKind::Exception => {
            s.severity = Some(Severity::Info);
            let label = if mem.context.as_deref().is_some_and(|c| {
                c.trim_start()
                    .to_ascii_lowercase()
                    .starts_with("by design:")
            }) {
                "by design"
            } else {
                "won't fix"
            };
            let reason = mem
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .unwrap_or(&mem.content);
            format!(
                "\n\n**Precedent:** A similar case was declared {label}{pr_part}: {reason}{link_part}"
            )
        }
        MemoryKind::FixPattern => {
            let resolution = mem
                .resolution
                .as_deref()
                .map(str::trim)
                .filter(|r| !r.is_empty())
                .unwrap_or(&mem.content);
            format!("\n\n**Precedent:** A similar case was fixed{pr_part}: {resolution}{link_part}")
        }
    };
    s.body.push_str(&note);
}

/// Isi komentar inline untuk satu temuan, labelled with `severity`.
pub(crate) fn format_inline(s: &Suggestion, severity: Severity) -> String {
    // Judul harus satu baris supaya tetap di dalam label tebal.
    let title = s.title.lines().collect::<Vec<_>>().join(" ");
    let label = format!("{REPLY_LABEL} · **{}:** {title}", severity_label(severity));
    let mut text = s.body.clone();
    if let Some(code) = &s.suggestion {
        let code = code.trim_end_matches(['\n', '\r']);
        // Fence satu backtick lebih panjang dari deretan backtick terpanjang di kode (minimal 3).
        let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
        let fence = "`".repeat((longest + 1).max(3));
        let _ = write!(text, "\n\n{fence}suggestion\n{code}\n{fence}");
    }
    adus_body(&label, &text)
}

/// Komentar ringkasan review. `skipped` = (path, [`SkipReason`]).
/// `ignored` = jumlah file yang cocok dengan daftar ignore (hanya jumlahnya yang ditampilkan,
/// bukan namanya).
/// `warnings` are listed last under **Notes** (e.g. a fallback to diff-only review).
pub(crate) fn format_summary(
    counts: &BTreeMap<Severity, usize>,
    skipped: &[(String, SkipReason)],
    ignored: usize,
    warnings: &[String],
    confirmed_fixed: usize,
) -> String {
    let mut out = String::new();
    let rows: Vec<String> = counts
        .iter()
        .rev() // critical dulu
        .filter(|(_, count)| **count > 0)
        .map(|(severity, count)| format!("- {}: {count}", severity_label(*severity)))
        .collect();
    if rows.is_empty() {
        out.push_str("No issues found.");
    } else {
        out.push_str(&rows.join("\n"));
    }
    if confirmed_fixed > 0 {
        out.push_str(&format!(
            "\n\n{confirmed_fixed} earlier finding(s) confirmed fixed."
        ));
    }
    match ignored {
        0 => {}
        1 => out.push_str("\n\n1 file ignored"),
        n => {
            let _ = write!(out, "\n\n{n} files ignored");
        }
    }
    if !skipped.is_empty() {
        out.push_str("\n\n**Skipped files**\n");
        let lines: Vec<String> = skipped
            .iter()
            .map(|(path, reason)| format!("- `{path}`: {}", reason.summary_label()))
            .collect();
        out.push_str(&lines.join("\n"));
    }
    if !warnings.is_empty() {
        out.push_str("\n\n**Notes**\n");
        let lines: Vec<String> = warnings.iter().map(|w| format!("- {w}")).collect();
        out.push_str(&lines.join("\n"));
    }
    adus_body(&format!("{REPLY_LABEL} reviewed this PR"), &out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::finding::FindingCategory;
    use crate::test_support::memory;

    #[test]
    fn format_inline_renders_marker_title_body_and_fence() {
        let s = Suggestion {
            file: "a.rs".into(),
            start_line: None,
            line: 2,
            severity: Some(Severity::Warning),
            category: Some(FindingCategory::Bug),
            title: "Possible panic".into(),
            body: "`unwrap` on user input.".into(),
            suggestion: Some("let x = y?;".into()),
            precedent: None,
        };
        let inline = format_inline(&s, Severity::Warning);
        assert!(
            inline.starts_with("<!-- adudu -->\n🤖 **Adudu** · **⚠️ Warning:** Possible panic\n")
        );
        assert!(inline.contains("`unwrap` on user input."));
        assert!(inline.ends_with("```suggestion\nlet x = y?;\n```"));

        let plain = format_inline(
            &Suggestion {
                suggestion: None,
                ..s.clone()
            },
            Severity::Warning,
        );
        assert!(!plain.contains("```"));

        let nested = format_inline(
            &Suggestion {
                file: "a.md".into(),
                title: "first\nsecond\r\nthird".into(),
                body: "b".into(),
                suggestion: Some("````rust\nx\n```\n\n".into()),
                ..s
            },
            Severity::Info,
        );
        assert!(nested.contains("**ℹ️ Info:** first second third\n"));
        assert!(nested.ends_with("`````suggestion\n````rust\nx\n```\n`````"));

        // The fallback title enrichment uses: at most 100 characters, the ellipsis included.
        let long = first_sentence_title(&"x".repeat(150));
        assert_eq!(long.chars().count(), 100);
        assert!(long.ends_with('…'));
        assert_eq!(first_sentence_title(&"x".repeat(100)), "x".repeat(100));
        assert_eq!(
            first_sentence_title("v1.2 breaks it\nmore"),
            "v1.2 breaks it"
        );
    }

    #[test]
    fn format_summary_renders_counts_ignored_skipped_and_notes() {
        let counts = BTreeMap::from([
            (Severity::Info, 1),
            (Severity::Warning, 0),
            (Severity::Critical, 2),
        ]);
        let skipped = [
            ("logo.png".to_string(), SkipReason::NoPatch),
            ("big.rs".to_string(), SkipReason::TooLarge),
        ];
        let warnings = [
            "Codebase context unavailable — reviewed diff only".to_string(),
            "Performance reviewer did not complete".to_string(),
        ];
        let summary = format_summary(&counts, &skipped, 3, &warnings, 2);
        assert!(summary.starts_with("<!-- adudu -->\n🤖 **Adudu** reviewed this PR\n\n"));
        assert!(summary.contains(
            "- 🚨 Critical: 2\n- ℹ️ Info: 1\n\n\
             2 earlier finding(s) confirmed fixed.\n\n\
             3 files ignored\n\n"
        ));
        assert!(!summary.contains("Warning"));
        assert!(summary.ends_with(
            "**Skipped files**\n\
             - `logo.png`: no diff available (binary or too large)\n\
             - `big.rs`: patch too large\n\n\
             **Notes**\n\
             - Codebase context unavailable — reviewed diff only\n\
             - Performance reviewer did not complete"
        ));

        let one = format_summary(&BTreeMap::new(), &[], 1, &[], 0);
        assert!(one.ends_with("No issues found.\n\n1 file ignored"));

        let empty = format_summary(&BTreeMap::from([(Severity::Info, 0)]), &[], 0, &[], 0);
        assert!(empty.contains(MARKER));
        assert!(empty.contains("No issues found."));
        assert!(!empty.contains("Skipped"));
        assert!(!empty.contains("ignored"));
        assert!(!empty.contains("Notes"));
    }

    fn base_suggestion(severity: Severity, precedent: Option<usize>) -> Suggestion {
        Suggestion {
            file: "src/a.rs".into(),
            start_line: None,
            line: 2,
            severity: Some(severity),
            category: None,
            title: "T".into(),
            body: "Original body.".into(),
            suggestion: None,
            precedent,
        }
    }

    #[test]
    fn exception_precedent_downgrades_to_info() {
        use crate::test_support::exception_memory;

        let memories = vec![
            exception_memory(
                "fallback content",
                Some("By design: internal endpoint"),
                Some("Auth is enforced by gateway"),
                Some(42),
                Some("https://github.com/org/repo/pull/42#discussion_r1"),
            ),
            exception_memory(
                "legacy path",
                Some("Won't fix: scheduled for removal"),
                None,
                None,
                Some("ftp://invalid-scheme.example.com"),
            ),
        ];

        let mut by_design = base_suggestion(Severity::Critical, Some(0));
        apply_precedent(&mut by_design, &memories);
        assert_eq!(by_design.severity, Some(Severity::Info));
        assert_eq!(
            by_design.body,
            "Original body.\n\n**Precedent:** A similar case was declared by design in PR #42: Auth is enforced by gateway ([link](https://github.com/org/repo/pull/42#discussion_r1))"
        );

        let mut wont_fix = base_suggestion(Severity::Warning, Some(1));
        apply_precedent(&mut wont_fix, &memories);
        assert_eq!(wont_fix.severity, Some(Severity::Info));
        assert_eq!(
            wont_fix.body,
            "Original body.\n\n**Precedent:** A similar case was declared won't fix: legacy path"
        );

        let memories_ci = vec![exception_memory(
            "fallback content",
            Some("  by design: internal endpoint"),
            Some("Auth is enforced by gateway"),
            None,
            None,
        )];
        let mut by_design_ci = base_suggestion(Severity::Warning, Some(0));
        apply_precedent(&mut by_design_ci, &memories_ci);
        assert_eq!(by_design_ci.severity, Some(Severity::Info));
        assert_eq!(
            by_design_ci.body,
            "Original body.\n\n**Precedent:** A similar case was declared by design: Auth is enforced by gateway"
        );
    }

    #[test]
    fn fix_pattern_precedent_keeps_severity() {
        use crate::test_support::fix_pattern_memory;

        let mut legacy_mem = fix_pattern_memory("old content", Some("Add null guard"), None, None);
        legacy_mem.evidence.clear();
        legacy_mem.source_url = Some("https://dev.azure.com/org/proj/_git/r/pullrequest/7".into());

        let memories = vec![legacy_mem];
        let mut s = base_suggestion(Severity::Critical, Some(0));
        apply_precedent(&mut s, &memories);
        assert_eq!(s.severity, Some(Severity::Critical));
        assert_eq!(
            s.body,
            "Original body.\n\n**Precedent:** A similar case was fixed: Add null guard ([link](https://dev.azure.com/org/proj/_git/r/pullrequest/7))"
        );
    }

    #[test]
    fn invalid_precedent_is_ignored() {
        let memories = vec![memory("a convention")];
        for precedent in [None, Some(0), Some(99)] {
            let mut s = base_suggestion(Severity::Warning, precedent);
            apply_precedent(&mut s, &memories);
            assert_eq!(s.severity, Some(Severity::Warning));
            assert_eq!(s.body, "Original body.");
        }
    }
}
