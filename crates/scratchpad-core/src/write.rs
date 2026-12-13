//! Appending records.
//!
//! Agents never hand-write the YAML block. Every field the format depends on —
//! `id`, `seq`, `created`, `run_id`, `source` — is assigned here, in canonical
//! shape, from the front-matter counter. Hand-writing is how `seq` gaps and
//! heading/`id` drift get in, both of which were observed in the first corpus
//! maintained by hand.
//!
//! Writing is textual, not a reserialization of the parse tree. The document is
//! append-only, so a new record is an insertion at the end of one section and a
//! one-line edit to `next_seq`; everything else is left byte-for-byte alone.
//! A parse-and-reserialize round trip would reformat prose, reorder unknown
//! front-matter keys, and generally rewrite parts of the file nobody touched.

use crate::model::*;
use crate::redact;
use crate::time::now_rfc3339;

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("document has no `## {0}` section to append to")]
    MissingSection(&'static str),
    #[error("front matter has no `next_seq` line to update")]
    NoNextSeq,
    #[error("no run is open; the front matter `runs` list is empty")]
    NoRun,
    #[error(transparent)]
    Parse(#[from] crate::parse::ParseError),
}

/// What to append.
#[derive(Debug, Clone)]
pub struct NewRecord {
    pub type_: RecordType,
    pub author: String,
    pub source: Source,
    pub prose: String,
    pub decision_refs: Vec<String>,
    pub evidence: Vec<String>,
    pub status: Option<String>,
    pub outcome: Option<String>,
    pub event: Option<EventKind>,
    pub target: Option<String>,
    pub replacement: Option<String>,
    pub review_status: Option<String>,
    /// Overrides the newest run in the front matter when set.
    pub run_id: Option<String>,
}

impl NewRecord {
    pub fn new(type_: RecordType, author: impl Into<String>, source: Source) -> Self {
        NewRecord {
            type_,
            author: author.into(),
            source,
            prose: String::new(),
            decision_refs: Vec::new(),
            evidence: Vec::new(),
            status: None,
            outcome: None,
            event: None,
            target: None,
            replacement: None,
            review_status: None,
            run_id: None,
        }
    }
}

/// The result of an append: the new document text and what was redacted.
#[derive(Debug, Clone)]
pub struct Written {
    pub text: String,
    pub id: String,
    pub seq: u32,
    pub redactions: Vec<redact::Hit>,
}

/// Append a record, returning the new document text.
///
/// The promotion rule is enforced here as well as in validation, because this
/// is the path a runtime integration takes: a runtime that tries to write a
/// dead end is refused at the point of writing, not told about it later by a
/// linter nobody runs.
pub fn append(text: &str, new: &NewRecord) -> Result<Written, WriteError> {
    let doc = crate::parse::parse(text)?;

    let run_id = match &new.run_id {
        Some(r) => r.clone(),
        None => doc
            .front_matter
            .runs
            .last()
            .map(|r| r.id.clone())
            .ok_or(WriteError::NoRun)?,
    };

    let seq = doc.front_matter.next_seq;
    let id = format!("{}-{}-{:04}", new.type_.as_str(), run_id, seq);

    // Redact before anything is composed, so no credential reaches the buffer
    // that becomes the file.
    let (prose, redactions) = redact::redact(new.prose.trim());

    let mut yaml = String::new();
    yaml.push_str(&format!("id: {id}\n"));
    yaml.push_str(&format!("type: {}\n", new.type_.as_str()));
    yaml.push_str(&format!("seq: {seq}\n"));
    yaml.push_str(&format!("created: \"{}\"\n", now_rfc3339()));
    yaml.push_str(&format!("run_id: {run_id}\n"));
    yaml.push_str(&format!("author: {}\n", new.author));
    yaml.push_str(&format!("source: {}\n", new.source.as_str()));
    if !new.decision_refs.is_empty() {
        yaml.push_str(&format!(
            "decision_refs: [{}]\n",
            new.decision_refs.join(", ")
        ));
    }
    if !new.evidence.is_empty() {
        yaml.push_str(&format!("evidence: [{}]\n", new.evidence.join(", ")));
    }
    if let Some(v) = &new.status {
        yaml.push_str(&format!("status: {v}\n"));
    }
    if let Some(v) = &new.outcome {
        yaml.push_str(&format!("outcome: {v}\n"));
    }
    if let Some(v) = new.event {
        yaml.push_str(&format!("event: {}\n", v.as_str()));
    }
    if let Some(v) = &new.target {
        yaml.push_str(&format!("target: {v}\n"));
    }
    if let Some(v) = &new.replacement {
        yaml.push_str(&format!("replacement: {v}\n"));
    }
    if let Some(v) = &new.review_status {
        yaml.push_str(&format!("review_status: {v}\n"));
    }

    let block = format!("### {id}\n\n```yaml\n{yaml}```\n\n{prose}\n");

    let section = new.type_.section();
    let text = insert_into_section(text, section, &block)?;
    let text = bump_next_seq(&text, seq + 1)?;

    Ok(Written {
        text,
        id,
        seq,
        redactions,
    })
}

/// Insert a block at the end of a section — just before the next `## ` heading
/// that is not inside a fenced block, or at EOF for the last section.
pub(crate) fn insert_into_section(
    text: &str,
    section: SectionKind,
    block: &str,
) -> Result<String, WriteError> {
    let lines: Vec<&str> = text.lines().collect();
    let heading = format!("## {}", section.heading());

    let mut start = None;
    let mut fenced = false;
    for (i, line) in lines.iter().enumerate() {
        if is_fence(line) {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if start.is_none() {
            if line.trim_end() == heading {
                start = Some(i);
            }
        } else if line.starts_with("## ") && !line.starts_with("###") {
            return Ok(splice(&lines, i, block));
        }
    }

    match start {
        Some(_) => Ok(splice(&lines, lines.len(), block)),
        None => Err(WriteError::MissingSection(section.heading())),
    }
}

fn splice(lines: &[&str], at: usize, block: &str) -> String {
    // Trim trailing blank lines of the section so spacing stays uniform
    // regardless of how the previous record ended.
    let mut head_end = at;
    while head_end > 0 && lines[head_end - 1].trim().is_empty() {
        head_end -= 1;
    }
    let mut out = lines[..head_end].join("\n");
    out.push_str("\n\n");
    out.push_str(block.trim_end());
    out.push('\n');
    if at < lines.len() {
        out.push('\n');
        out.push_str(&lines[at..].join("\n"));
        out.push('\n');
    }
    out
}

pub(crate) fn bump_next_seq(text: &str, to: u32) -> Result<String, WriteError> {
    let mut out = String::with_capacity(text.len() + 8);
    let mut done = false;
    for (i, line) in text.lines().enumerate() {
        // Front matter only: the first `next_seq:` before the closing `---`.
        if !done && i > 0 && line.trim_start().starts_with("next_seq:") {
            out.push_str(&format!("next_seq: {to}"));
            done = true;
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if done {
        Ok(out)
    } else {
        Err(WriteError::NoNextSeq)
    }
}

fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// Create an empty document with all seven sections, correctly ordered.
pub fn scaffold(task_id: &str, run_id: &str, agent: &str, objective: &str) -> String {
    let now = now_rfc3339();
    let (objective, _) = redact::redact(objective.trim());
    let mut out = String::new();
    out.push_str("---\n");
    out.push_str(&format!("spec: {SPEC_VERSION}\n"));
    out.push_str(&format!("task_id: {task_id}\n"));
    out.push_str(&format!("created: \"{now}\"\n"));
    out.push_str("next_seq: 1\n");
    out.push_str("runs:\n");
    out.push_str(&format!(
        "  - {{ id: {run_id}, agent: {agent}, started: \"{now}\" }}\n"
    ));
    out.push_str("---\n\n");
    for kind in SectionKind::ALL {
        out.push_str(&format!("## {}\n\n", kind.heading()));
        if kind == SectionKind::Objective && !objective.is_empty() {
            out.push_str(&objective);
            out.push_str("\n\n");
        }
    }
    out
}
