//! Explicit three-way reconciliation of append-only histories.
//! Identity is the existing record ID, never the serialized position.
use crate::{sharing, write, ParsedDocument, Record, RecordType};
use std::collections::{BTreeMap, BTreeSet};

type Result<T> = std::result::Result<T, String>;

struct History<'a> {
    text: &'a str,
    doc: ParsedDocument,
    blocks: BTreeMap<String, String>,
}

impl<'a> History<'a> {
    fn new(text: &'a str) -> Result<Self> {
        let doc = sharing::checked(text)?;
        let mut runs = BTreeSet::new();
        if doc.front_matter.runs.iter().any(|r| !runs.insert(&r.id))
            || doc.records().any(|r| {
                !runs.contains(&r.meta.run_id)
                    || crate::validate::parse_id(r.id()).map(|v| v.1)
                        != Some(r.meta.run_id.as_str())
            })
        {
            return Err("ambiguous run attribution".into());
        }
        // Keep unknown fields, formatting, comments and fenced prose intact.
        let lines: Vec<_> = text.lines().collect();
        let mut end = lines.len();
        let mut blocks = BTreeMap::new();
        for section in doc.sections.iter().rev() {
            for r in section.records.iter().rev() {
                let start = r.line - 1;
                let mut block = lines[start..end].to_vec();
                while block.last().is_some_and(|s| s.trim().is_empty()) {
                    block.pop();
                }
                let index = block
                    .iter()
                    .position(|v| v.starts_with("```yaml"))
                    .ok_or("expected canonical YAML record")?;
                let seq = block
                    .iter_mut()
                    .skip(index + 1)
                    .take_while(|v| !v.starts_with("```"))
                    .find(|v| v.starts_with("seq:"))
                    .ok_or("expected canonical seq")?;
                if *seq != format!("seq: {}", r.seq()) {
                    return Err("cannot safely resequence record".into());
                }
                *seq = "seq: ";
                blocks.insert(r.id().to_owned(), block.join("\n"));
                end = start;
            }
            end = section.line - 1;
        }
        Ok(Self { text, doc, blocks })
    }
}

fn exclusive(r: &Record) -> Option<&str> {
    match r.type_() {
        RecordType::State => Some("STATE"),
        RecordType::Plan => Some("PLAN"),
        RecordType::Evt => r.meta.target.as_deref(),
        _ => None,
    }
}

/// Both inputs must extend the same base with the same task and run registry.
/// The left stream keeps its order. Only right-exclusive records receive new
/// positions. Refuse ambiguous identities and competing changes in standing.
pub fn reconcile(base: &str, left: &str, right: &str) -> Result<String> {
    let base = History::new(base)?;
    let left = History::new(left)?;
    let right = History::new(right)?;
    for side in [&left, &right] {
        sharing::extends(base.text, side.text)
            .map_err(|_| "input does not extend the common base")?;
    }
    let mut touched = BTreeSet::new();
    for r in left.doc.records() {
        if let Some(other) = right.blocks.get(r.id()) {
            if other != &left.blocks[r.id()] {
                return Err(format!("conflicting ID {}", r.id()));
            }
        } else if let Some(key) = exclusive(r) {
            touched.insert(key);
        }
    }
    let mut text = left.text.to_owned();
    let mut next = left.doc.front_matter.next_seq;
    let mut last_shared = 0;
    let mut added = false;
    for r in right.doc.records_by_seq() {
        if let Some(old) = left.doc.record(r.id()) {
            if added || old.seq() <= last_shared {
                return Err("incompatible record order".into());
            }
            last_shared = old.seq();
            continue;
        }
        if let Some(key) = exclusive(r) {
            if touched.contains(key) {
                return Err(format!("competing changes to {key}"));
            }
        }
        added = true;
        let block = right.blocks[r.id()].replacen("\nseq: \n", &format!("\nseq: {next}\n"), 1);
        text = write::insert_into_section(&text, r.section, &block)
            .map_err(|_| "cannot insert record")?;
        next += 1;
    }
    if !added {
        return Ok(text);
    }
    text = write::bump_next_seq(&text, next).map_err(|_| "cannot update counter")?;
    let out = History::new(&text)?;
    sharing::extends(left.text, &text)?;
    if out.doc.front_matter.next_seq != next
        || right
            .blocks
            .iter()
            .any(|(id, b)| out.blocks.get(id) != Some(b))
    {
        return Err("lossless merge verification failed".into());
    }
    Ok(text)
}
