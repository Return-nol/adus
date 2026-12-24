//! The types a finding is made of, shared by every review stage.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use adus_core::types::Severity;
use adus_git::diff::{commentable_hunks, commentable_lines, same_hunk};
use serde::Serialize;

use crate::specialists::SpecialistKind;

/// Which lens a finding belongs to. The generalist names it; a specialist's findings default to
/// its own (`SpecialistKind::category`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum FindingCategory {
    Bug,
    Security,
    Performance,
    /// Breaks a team rule or a repository instruction.
    RepoInstruction,
}

impl FindingCategory {
    /// `"bug"`, `"security"`, `"performance"` or `"repo_instruction"`, ignoring case and
    /// surrounding whitespace.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "bug" => Some(Self::Bug),
            "security" => Some(Self::Security),
            "performance" => Some(Self::Performance),
            "repo_instruction" => Some(Self::RepoInstruction),
            _ => None,
        }
    }
}

/// Satu temuan dari LLM untuk satu baris (atau rentang baris) di file baru.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Suggestion {
    pub file: String,
    /// First line of the span `start_line..=line` of existing new-file lines the finding (and its
    /// `suggestion`) covers. `None`, or a value equal to `line` (which parsing turns into `None`),
    /// means a single-line finding.
    pub start_line: Option<u32>,
    pub line: u32,
    /// `None` until classified: the lean Finder output carries none, and `classify_severity`
    /// fills it after verification.
    pub severity: Option<Severity>,
    /// `None` when the model named no valid category and its Finder role implies none.
    pub category: Option<FindingCategory>,
    /// Empty for lean Finder output until `enrich_suggestions` sets it after verification.
    pub title: String,
    pub body: String,
    /// Kode pengganti untuk baris/rentang itu (opsional).
    pub suggestion: Option<String>,
    /// Optional 0-based index into `<memories>` when this finding matches an exception or fix pattern.
    pub precedent: Option<usize>,
}

#[cfg(test)]
impl AsRef<Suggestion> for Suggestion {
    fn as_ref(&self) -> &Suggestion {
        self
    }
}

#[cfg(test)]
impl AsMut<Suggestion> for Suggestion {
    fn as_mut(&mut self) -> &mut Suggestion {
        self
    }
}

/// Baris dan rentang hunk sisi kanan pada satu file yang valid untuk dikomentari.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct CommentableRange {
    pub lines: BTreeSet<u32>,
    pub hunks: Vec<RangeInclusive<u32>>,
}

impl CommentableRange {
    pub(crate) fn from_patch(patch: &str) -> Self {
        Self {
            lines: commentable_lines(patch),
            hunks: commentable_hunks(patch),
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Whether `start_line < line` and both lie in one diff hunk.
    pub(crate) fn spans_one_hunk(&self, start_line: u32, line: u32) -> bool {
        same_hunk(&self.hunks, start_line, line)
    }
}

/// A finding from a Finder agent, waiting for verification.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CandidateFinding {
    pub suggestion: Suggestion,
    /// The Finder role that reported it (`Generalist` as a placeholder for a Sharded Rules
    /// finding, which no Finder role reported).
    pub specialist: SpecialistKind,
    /// The Finder opened its file with `read_file` (in Pass 1 or Pass 2).
    pub investigated_by_finder: bool,
    /// The pass that produced it.
    pub origin: FinderPass,
}

impl AsRef<Suggestion> for CandidateFinding {
    fn as_ref(&self) -> &Suggestion {
        &self.suggestion
    }
}

impl AsMut<Suggestion> for CandidateFinding {
    fn as_mut(&mut self) -> &mut Suggestion {
        &mut self.suggestion
    }
}

/// Which pass produced a finding: one of the Finder's, or the Sharded Rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FinderPass {
    Pass1,
    /// The second, `synthesis-rescue` pass.
    SynthesisRescue,
    /// Recovered from a pass's prose by the fast model.
    ProseRecovery,
    /// A team-rule violation the Sharded Rules verified with evidence (`rules_judge.rs`); it
    /// skips the Verifier.
    ShardedRules,
}

impl FinderPass {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Pass1 => "pass1",
            Self::SynthesisRescue => "synthesis_rescue",
            Self::ProseRecovery => "prose_recovery",
            Self::ShardedRules => "sharded_rules",
        }
    }
}
