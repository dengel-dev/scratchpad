//! Shared validation for the local/cloud boundary. File-only usage is unchanged.
use crate::{parse, redact, validate, ParsedDocument, SPEC_VERSION};

pub const MAX_BYTES: usize = 256 * 1024;
pub const MAX_TTL: u64 = 7 * 86400;

pub fn valid_task(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

/// Check the entire document, including imported metadata. Never echo input
/// into an error. Cloud links must not become records in another handoff.
pub fn checked(text: &str) -> Result<ParsedDocument, &'static str> {
    if text.len() > MAX_BYTES {
        return Err("Scratchpad exceeds 256 KiB");
    }
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err("control character in Scratchpad");
    }
    if !redact::redact(text).1.is_empty() {
        return Err("possible credential in Scratchpad, remove it before sharing");
    }
    let mut doc = parse::parse_document(text, true).map_err(|_| "invalid Scratchpad document")?;
    if doc.front_matter.spec.as_deref() != Some(SPEC_VERSION)
        || !valid_task(&doc.front_matter.task_id)
    {
        return Err("expected scratchpad/0.1 and a task ID of 1-64 letters, digits, _ or -");
    }
    if doc.records().count() > 1024
        || doc.records().any(|r| r.seq() > 1024)
        || doc.front_matter.next_seq as usize != doc.records().count() + 1
    {
        return Err("invalid or excessive Scratchpad sequence");
    }
    validate(&mut doc);
    if doc.has_errors() || !doc.invalid_records.is_empty() {
        return Err("invalid Scratchpad, run lint locally");
    }
    Ok(doc)
}

/// Remove only records that were appended since the common revision.
/// Use parser line numbers so fenced examples and unknown metadata survive.
/// The writer normalizes line endings, section spacing and next_seq.
fn history(text: &str, doc: &ParsedDocument, from: u32) -> Vec<String> {
    let lines: Vec<_> = text.lines().collect();
    let mut blocks = vec![(0, false)];
    for section in &doc.sections {
        blocks.push((section.line - 1, false));
        for record in &section.records {
            blocks.push((record.line - 1, record.seq() >= from));
        }
    }
    blocks.push((lines.len(), true));
    let mut out = Vec::new();
    for pair in blocks.windows(2) {
        let (start, skip) = pair[0];
        if skip {
            continue;
        }
        let mut end = pair[1].0;
        while end > start && lines[end - 1].trim().is_empty() {
            end -= 1;
        }
        let mut block = lines[start..end].to_vec();
        if start == 0 {
            for line in block.iter_mut().skip(1).take_while(|l| l.trim() != "---") {
                if line.starts_with("next_seq:") {
                    *line = "next_seq:";
                }
            }
        }
        out.push(block.join("\n"));
    }
    out
}

pub fn extends(prior: &str, updated: &str) -> Result<(), &'static str> {
    let old = checked(prior)?;
    if prior == updated {
        return Ok(());
    }
    let new = checked(updated)?;
    let next = old.front_matter.next_seq;
    if new.front_matter.next_seq <= next
        || history(prior, &old, next) != history(updated, &new, next)
    {
        return Err(
            "histories diverged. Pull into a separate directory and reconcile before retrying",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        write::{append, scaffold, NewRecord},
        RecordType, Source,
    };

    #[test]
    fn only_a_continuation_can_replace_an_existing_copy() {
        let start = scaffold("login", "r01", "agent", "Test login");
        let mut checkpoint = NewRecord::new(RecordType::State, "local", Source::Agent);
        checkpoint.prose = "cargo check && cargo test with &str".into();
        let old = append(&start, &checkpoint).unwrap().text;
        let mut decision = NewRecord::new(RecordType::Dec, "worker", Source::Agent);
        decision.prose = "Retain the fixture".into();
        let new = append(&old, &decision).unwrap().text;
        assert!(extends(&old, &new).is_ok());
        assert!(extends(&old, &old).is_ok());
        assert!(extends(&new, &old).is_err());
        for (from, to) in [
            ("Test login", "Other goal"),
            ("cargo check", "other command"),
            ("agent: agent", "agent: another"),
            ("task_id: login", "task_id: another"),
        ] {
            assert!(extends(&old, &new.replace(from, to)).is_err());
        }
    }

    #[test]
    fn cloud_checks_boundary_conditions_before_validation() {
        let text = scaffold("login", "r01", "agent", "Test");
        for bad in [
            "../path",
            "foo.md",
            ".",
            "a/b",
            "",
            "a\\b",
            "foo#bar",
            &"x".repeat(65),
        ] {
            assert!(!valid_task(bad));
        }
        assert!(checked(&"x".repeat(MAX_BYTES + 1)).is_err());
        assert!(checked(&text.replace("next_seq: 1", "next_seq: 4294967295")).is_err());
        assert!(checked(&text.replace("Test", "secret='unterminated")).is_err());
        assert!(checked(&text.replace("Test", "api_key=abcdefgh")).is_err());
        assert!(checked(&text.replace("runs:", "runs: &alias")).is_err());
    }

    #[test]
    fn link_secrets_are_redacted_even_in_local_prose() {
        for role in ["r", "w", "o"] {
            let key = format!("{role}.{}", "a".repeat(64));
            let link = format!("https://cloud.scratchpad.md/v1/pads/id/task.md#{key}");
            assert!(checked(&format!(
                "{}\n{link}",
                scaffold("task", "r01", "agent", "Test")
            ))
            .is_err());
            assert!(!redact::redact(&link).0.contains(&key));
        }
    }
}
