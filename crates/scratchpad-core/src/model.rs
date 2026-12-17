//! The data model: front matter, records, sections, and the parsed document.
//!
//! Two things carry the design and are worth stating once, here:
//!
//! 1. `seq` is a **document-wide** counter and the only ordering that matters.
//!    Records are *not* ordered within their section — the real corpus has a
//!    Decisions section running 25, 20, 21, 31, 30 — so anything that needs
//!    order sorts by `seq` and never relies on file position.
//! 2. A record's *effective* state is never stored. It is folded from the
//!    events targeting it (see [`crate::fold`]). Nothing in this module
//!    answers "is this dead end still active"; that is a computed question.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// The Markdown file marker. Protocol 0.7 retains this layout for compatibility.
///
/// Stamped into the front matter of every document the CLI creates or appends
/// to. Recording it costs one line now; adding it after a corpus exists leaves
/// that corpus ambiguous about which format version produced it.
pub const SPEC_VERSION: &str = "scratchpad/0.1";

/// Record kinds. The prefix of a record's ID is always its type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RecordType {
    /// A choice made, with reasoning.
    #[serde(rename = "DEC")]
    Dec,
    /// Something that failed, why, and what to do instead.
    #[serde(rename = "DE")]
    De,
    /// A snapshot of where the task stands. Latest wins.
    #[serde(rename = "STATE")]
    State,
    /// A check that was run and its outcome.
    #[serde(rename = "VER")]
    Ver,
    /// What to do next. Latest wins.
    #[serde(rename = "PLAN")]
    Plan,
    /// A status change targeting an earlier record.
    #[serde(rename = "EVT")]
    Evt,
}

impl RecordType {
    pub fn as_str(self) -> &'static str {
        match self {
            RecordType::Dec => "DEC",
            RecordType::De => "DE",
            RecordType::State => "STATE",
            RecordType::Ver => "VER",
            RecordType::Plan => "PLAN",
            RecordType::Evt => "EVT",
        }
    }

    pub fn from_prefix(s: &str) -> Option<Self> {
        Some(match s {
            "DEC" => RecordType::Dec,
            "DE" => RecordType::De,
            "STATE" => RecordType::State,
            "VER" => RecordType::Ver,
            "PLAN" => RecordType::Plan,
            "EVT" => RecordType::Evt,
            _ => return None,
        })
    }

    /// The section a record of this type belongs in.
    pub fn section(self) -> SectionKind {
        match self {
            RecordType::Dec => SectionKind::Decisions,
            RecordType::De => SectionKind::DeadEnds,
            RecordType::State => SectionKind::CurrentState,
            RecordType::Ver => SectionKind::Verification,
            RecordType::Plan => SectionKind::NextSteps,
            RecordType::Evt => SectionKind::Events,
        }
    }
}

impl fmt::Display for RecordType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Who or what wrote a record.
///
/// This is a provenance axis, not an authority ranking. A `runtime` record is
/// not outranked by a `human` one — they answer different questions. What it
/// does support is the promotion rule: only `agent` and `human` may author a
/// dead end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Runtime,
    Agent,
    Human,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Runtime => "runtime",
            Source::Agent => "agent",
            Source::Human => "human",
        }
    }
}

impl fmt::Display for Source {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The four event kinds. Nothing else changes a record's state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    /// A dead end no longer applies.
    Resolved,
    /// A resolved dead end applies again.
    Reopened,
    /// A decision has been replaced by another.
    Superseded,
    /// A record has been reviewed. Does not change active/inactive state.
    Reviewed,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Resolved => "resolved",
            EventKind::Reopened => "reopened",
            EventKind::Superseded => "superseded",
            EventKind::Reviewed => "reviewed",
        }
    }
}

impl fmt::Display for EventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The seven sections, in their required order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SectionKind {
    Objective,
    Decisions,
    DeadEnds,
    CurrentState,
    Verification,
    NextSteps,
    Events,
}

impl SectionKind {
    /// Required order. A document must contain all seven, in this sequence.
    pub const ALL: [SectionKind; 7] = [
        SectionKind::Objective,
        SectionKind::Decisions,
        SectionKind::DeadEnds,
        SectionKind::CurrentState,
        SectionKind::Verification,
        SectionKind::NextSteps,
        SectionKind::Events,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            SectionKind::Objective => "Objective",
            SectionKind::Decisions => "Decisions",
            SectionKind::DeadEnds => "Dead Ends",
            SectionKind::CurrentState => "Current State",
            SectionKind::Verification => "Verification",
            SectionKind::NextSteps => "Next Steps",
            SectionKind::Events => "Events",
        }
    }

    pub fn from_heading(s: &str) -> Option<Self> {
        Some(match s.trim() {
            "Objective" => SectionKind::Objective,
            "Decisions" => SectionKind::Decisions,
            "Dead Ends" => SectionKind::DeadEnds,
            "Current State" => SectionKind::CurrentState,
            "Verification" => SectionKind::Verification,
            "Next Steps" => SectionKind::NextSteps,
            "Events" => SectionKind::Events,
            _ => return None,
        })
    }

    /// Objective is prose only; every other section holds records.
    pub fn holds_records(self) -> bool {
        self != SectionKind::Objective
    }
}

impl fmt::Display for SectionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.heading())
    }
}

/// A run: one continuous agent session. Runs own their ID; two writers sharing
/// a run ID is the one way `TYPE-rNN-NNNN` can collide.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Run {
    pub id: String,
    pub agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<String>,
}

/// What the records are *about* — used to report staleness at replay time.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subject {
    pub scheme: String,
    pub revision: String,
}

/// Document front matter.
///
/// Unknown keys are preserved in `extra` and written back out, so a document
/// written by a newer version does not lose fields when this one touches it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrontMatter {
    pub task_id: String,
    pub created: String,
    /// The counter `append` draws from. Always one past the highest `seq`.
    pub next_seq: u32,
    #[serde(default)]
    pub runs: Vec<Run>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<Subject>,
    /// Format version, e.g. `scratchpad/0.1`. Absent in pre-0.1 documents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_yaml::Value>,
}

/// The YAML block of a record. Mandatory fields are typed; the rest are
/// per-type optionals, and anything unrecognised survives in `extra`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecordMeta {
    pub id: String,
    #[serde(rename = "type")]
    pub type_: RecordType,
    pub seq: u32,
    pub created: String,
    pub run_id: String,
    pub author: String,
    pub source: Source,

    /// DEC, PLAN — decisions this record builds on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub decision_refs: Vec<String>,
    /// DE, VER — records substantiating this one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<String>,
    /// DE, STATE — the author's own declared status. Advisory: the effective
    /// state is folded from events, not read from here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// VER — `pass`, `fail`, or `error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,

    /// EVT — which of the four kinds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<EventKind>,
    /// EVT — the record whose state this changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// EVT `superseded` — the decision replacing the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replacement: Option<String>,
    /// EVT `reviewed` — `accepted`, `rejected`, ...
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_status: Option<String>,

    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_yaml::Value>,
}

/// A well-formed record: its YAML metadata plus the prose that follows it.
#[derive(Debug, Clone)]
pub struct Record {
    /// The `###` heading text, kept so it can be checked against `meta.id`.
    /// The two drift easily when a record is edited by hand, and a heading
    /// that disagrees with its YAML makes the document lie to a human reader
    /// while still parsing cleanly.
    pub heading: String,
    pub meta: RecordMeta,
    /// Verbatim prose between the closing fence and the next heading.
    ///
    /// This is untrusted text written by an earlier run. It is never
    /// interpreted here, and [`crate::replay`] escapes it before it reaches a
    /// model.
    pub prose: String,
    /// Which section the record was actually found in — not necessarily the
    /// one its type calls for. That mismatch is a validation finding.
    pub section: SectionKind,
    /// 1-based line of the `###` heading, for diagnostics.
    pub line: usize,
}

impl Record {
    pub fn id(&self) -> &str {
        &self.meta.id
    }
    pub fn seq(&self) -> u32 {
        self.meta.seq
    }
    pub fn type_(&self) -> RecordType {
        self.meta.type_
    }
}

/// A record that could not be parsed into [`Record`], kept as opaque text.
///
/// Malformed records never enter the typed AST — a document with one bad block
/// still parses, still validates everything else, and still replays. What it
/// must not do is silently drop the bad block.
#[derive(Debug, Clone)]
pub struct InvalidRecord {
    /// The heading text, e.g. `DEC-r01-0007`, when there was one.
    pub heading: String,
    pub raw: String,
    pub section: SectionKind,
    pub line: usize,
    pub reason: String,
}

/// One section of the document.
#[derive(Debug, Clone)]
pub struct Section {
    pub kind: SectionKind,
    /// Prose appearing before the first record. For Objective, this is all of it.
    pub prose: String,
    /// Records in file order. Sort by `seq` if you need chronology.
    pub records: Vec<Record>,
    pub line: usize,
}

/// Severity of a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// The document violates the format. `lint` exits non-zero.
    Error,
    /// Legal but probably not intended.
    Warning,
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        })
    }
}

/// A single finding, anchored to a line and — where one exists — a record ID.
#[derive(Debug, Clone)]
pub struct Diagnostic {
    pub severity: Severity,
    pub line: usize,
    pub record_id: Option<String>,
    pub message: String,
}

impl Diagnostic {
    pub fn error(line: usize, id: Option<&str>, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            line,
            record_id: id.map(str::to_string),
            message: message.into(),
        }
    }
    pub fn warning(line: usize, id: Option<&str>, message: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Warning,
            line,
            record_id: id.map(str::to_string),
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: ", self.line, self.severity)?;
        if let Some(id) = &self.record_id {
            write!(f, "[{id}] ")?;
        }
        f.write_str(&self.message)
    }
}

/// The result of parsing a document.
#[derive(Debug, Clone)]
pub struct ParsedDocument {
    pub front_matter: FrontMatter,
    pub sections: Vec<Section>,
    pub invalid_records: Vec<InvalidRecord>,
    pub diagnostics: Vec<Diagnostic>,
}

impl ParsedDocument {
    /// Every valid record, in file order.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.sections.iter().flat_map(|s| s.records.iter())
    }

    /// Every valid record, ordered by `seq` — the canonical history.
    pub fn records_by_seq(&self) -> Vec<&Record> {
        let mut v: Vec<&Record> = self.records().collect();
        v.sort_by_key(|r| r.seq());
        v
    }

    pub fn section(&self, kind: SectionKind) -> Option<&Section> {
        self.sections.iter().find(|s| s.kind == kind)
    }

    pub fn record(&self, id: &str) -> Option<&Record> {
        self.records().find(|r| r.id() == id)
    }

    /// The Objective prose. Never dropped from replay.
    pub fn objective(&self) -> &str {
        self.section(SectionKind::Objective)
            .map(|s| s.prose.as_str())
            .unwrap_or("")
            .trim()
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }
}
