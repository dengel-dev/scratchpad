//! # scratchpad-core
//!
//! Parse, validate, fold and replay [SCRATCHPAD.md](https://scratchpad.md)
//! task-handoff records.
//!
//! ## What the format is for
//!
//! When an agent run ends, what it *learned* dies with its context window. The
//! next run starts cold and repeats the same failures. Conversation logs and
//! execution traces preserve what happened; they do not preserve **negative
//! knowledge** — what was tried, why it failed, and what to do instead — which
//! is the expensive part to rediscover.
//!
//! A scratchpad is one append-only file per task. Nothing is edited, nothing is
//! deleted, and a later run reads back a budgeted summary before it starts.
//!
//! ## Three invariants worth knowing before reading the code
//!
//! **`seq` is the only ordering.** It is document-wide and contiguous from 1.
//! Records are not ordered within their section, so anything chronological
//! sorts by `seq`. References must point *backwards*, which is what lets a
//! single forward pass resolve every reference and fold every state machine.
//!
//! **State is folded, never stored.** Whether a dead end still applies is
//! computed from the events targeting it. See [`fold`].
//!
//! **The runtime never creates a dead end.** A failed command is a `VER` with
//! `outcome: fail`. Promoting it to a dead end requires an agent or a human
//! writing a diagnosis *and* an alternative. This is the rule that keeps replay
//! worth reading rather than a log of flaky-network noise, and it is enforced
//! in both [`validate`] and [`write`].
//!
//! ## Example
//!
//! ```no_run
//! use scratchpad_core::{parse, validate, replay};
//!
//! let text = std::fs::read_to_string(".scratchpad/task_login.md")?;
//! let mut doc = parse::parse(&text)?;
//! validate::validate(&mut doc);
//!
//! for d in &doc.diagnostics {
//!     eprintln!("{d}");
//! }
//!
//! let opts = replay::Options { budget: Some(2000), ..Default::default() };
//! print!("{}", replay::replay(&doc, &opts).render());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

pub mod fold;
pub mod merge;
pub mod model;
pub mod parse;
pub mod redact;
pub mod replay;
pub mod sharing;
pub mod time;
pub mod validate;
pub mod write;

pub use model::{
    Diagnostic, EventKind, FrontMatter, InvalidRecord, ParsedDocument, Record, RecordMeta,
    RecordType, Run, Section, SectionKind, Severity, Source, Subject, SPEC_VERSION,
};
pub use parse::{parse, ParseError};
pub use validate::validate;

/// Parse and validate in one step.
pub fn load(text: &str) -> Result<ParsedDocument, ParseError> {
    let mut doc = parse(text)?;
    validate(&mut doc);
    Ok(doc)
}
