//! Validation.
//!
//! Because references point strictly backwards — a record may only cite
//! records with a lower `seq` — one forward pass in `seq` order resolves every
//! reference and folds every state machine. Nothing here needs a second pass
//! or a work list.
//!
//! The check set is deliberately small. Four of these were written by hand
//! against the first real corpus and each one caught an actual error within
//! 37 records: `seq` contiguity, type-vs-section, backward references, and
//! heading-vs-`id`. They are cheap and they earn their place. Rules that would
//! only matter for interoperating with a second implementation are not here,
//! because there is no second implementation yet.

use crate::model::*;
use std::collections::HashMap;

/// Validate a parsed document, appending findings to its diagnostics.
pub fn validate(doc: &mut ParsedDocument) {
    let mut found = Vec::new();
    check_sections(doc, &mut found);
    check_ids(doc, &mut found);
    check_seq(doc, &mut found);
    check_references(doc, &mut found);
    check_events(doc, &mut found);
    check_promotion_rule(doc, &mut found);
    found.sort_by_key(|d| (d.line, d.severity));
    doc.diagnostics.extend(found);
}

/// All seven sections present, in the required order.
fn check_sections(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    let present: Vec<SectionKind> = doc.sections.iter().map(|s| s.kind).collect();

    for kind in SectionKind::ALL {
        if !present.contains(&kind) {
            out.push(Diagnostic::error(
                1,
                None,
                format!("required section `## {}` is missing", kind.heading()),
            ));
        }
    }

    // An empty required section is fine; one that is out of order is not.
    let mut highest = None;
    for section in &doc.sections {
        if let Some(prev) = highest {
            if section.kind < prev {
                out.push(Diagnostic::error(
                    section.line,
                    None,
                    format!(
                        "section `## {}` is out of order; required order is {}",
                        section.kind.heading(),
                        SectionKind::ALL
                            .iter()
                            .map(|k| k.heading())
                            .collect::<Vec<_>>()
                            .join(" → ")
                    ),
                ));
            }
        }
        highest = Some(section.kind.max(highest.unwrap_or(section.kind)));
    }
}

/// ID shape, uniqueness, heading agreement, prefix/type agreement, and the
/// section a record actually landed in.
fn check_ids(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    let mut seen: HashMap<&str, usize> = HashMap::new();

    for record in doc.records() {
        let id = record.id();

        if let Some(&first) = seen.get(id) {
            out.push(Diagnostic::error(
                record.line,
                Some(id),
                format!("duplicate record id; first defined on line {first}"),
            ));
        } else {
            seen.insert(id, record.line);
        }

        match parse_id(id) {
            Some((prefix, _run, _n)) => {
                if prefix != record.type_() {
                    out.push(Diagnostic::error(
                        record.line,
                        Some(id),
                        format!(
                            "id prefix `{prefix}` does not match `type: {}`",
                            record.type_()
                        ),
                    ));
                }
            }
            None => out.push(Diagnostic::error(
                record.line,
                Some(id),
                "id does not match the required form TYPE-rNN-NNNN".to_string(),
            )),
        }

        // Caught twice in the first real corpus, both times a DEC filed under
        // Dead Ends. A record in the wrong section is invisible to any fold
        // that selects by section, so it fails silently rather than loudly.
        if record.section != record.type_().section() {
            out.push(Diagnostic::error(
                record.line,
                Some(id),
                format!(
                    "a {} record is in `## {}` but belongs in `## {}`",
                    record.type_(),
                    record.section.heading(),
                    record.type_().section().heading()
                ),
            ));
        }

        // Trivially divergent when a record is edited by hand: the heading is
        // what a human reads, the YAML is what the tool reads.
        if record.heading != *id {
            out.push(Diagnostic::error(
                record.line,
                Some(id),
                format!("heading `### {}` disagrees with `id: {id}`", record.heading),
            ));
        }

        if record.meta.run_id.is_empty() {
            out.push(Diagnostic::error(
                record.line,
                Some(id),
                "`run_id` is empty",
            ));
        }
    }

    // A run id used by a record but never declared makes provenance unresolvable.
    let declared: Vec<&str> = doc
        .front_matter
        .runs
        .iter()
        .map(|r| r.id.as_str())
        .collect();
    if !declared.is_empty() {
        for record in doc.records() {
            if !declared.contains(&record.meta.run_id.as_str()) {
                out.push(Diagnostic::warning(
                    record.line,
                    Some(record.id()),
                    format!(
                        "`run_id: {}` is not declared in the front matter `runs` list",
                        record.meta.run_id
                    ),
                ));
            }
        }
    }
}

/// `seq` contiguous from 1, and `next_seq` one past the highest.
///
/// Caught in the first real corpus: 25 written where 24 was next. Nothing
/// complains at write time, and the gap silently breaks the ordering guarantee
/// that replay depends on.
///
/// A *forward* jump is an error: it names the first missing number and the
/// record that jumped, then resyncs so a later contiguous run is not reported
/// again. A backward jump (a duplicate) is also an error.
fn check_seq(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    let ordered = doc.records_by_seq();
    if ordered.is_empty() {
        return;
    }

    let mut expected = 1;
    for record in &ordered {
        let seq = record.seq();
        if seq == expected {
            expected += 1;
            continue;
        }
        if seq < expected {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                format!("duplicate seq {seq}"),
            ));
        } else {
            // A forward jump leaves a gap: report the first missing number and
            // the record that jumped, then resync so the rest is checked from
            // the jump point, not reported again.
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                format!("seq {expected} is missing (this record is seq {seq})"),
            ));
            expected = seq + 1;
        }
    }

    let highest = ordered.last().unwrap().seq();
    if doc.front_matter.next_seq != highest + 1 {
        out.push(Diagnostic::error(
            1,
            None,
            format!(
                "front matter `next_seq: {}` should be {} (highest seq is {highest})",
                doc.front_matter.next_seq,
                highest + 1
            ),
        ));
    }
}

/// Every reference resolves, and points backwards.
///
/// Backwardness is what makes a single forward pass sufficient. It is also a
/// real error class: the first corpus had a record citing a VER with a *higher*
/// seq, which is a claim to have used evidence that did not exist yet.
fn check_references(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    let by_id: HashMap<&str, &Record> = doc.records().map(|r| (r.id(), r)).collect();

    for record in doc.records() {
        let refs = record
            .meta
            .decision_refs
            .iter()
            .map(|r| ("decision_refs", r))
            .chain(record.meta.evidence.iter().map(|r| ("evidence", r)))
            .chain(record.meta.replacement.iter().map(|r| ("replacement", r)));

        for (field, target) in refs {
            let Some(other) = by_id.get(target.as_str()) else {
                out.push(Diagnostic::error(
                    record.line,
                    Some(record.id()),
                    format!("`{field}` points at `{target}`, which does not exist"),
                ));
                continue;
            };
            if other.seq() >= record.seq() {
                out.push(Diagnostic::error(
                    record.line,
                    Some(record.id()),
                    format!(
                        "`{field}` points forwards at `{target}` (seq {} >= {})); \
                         references must point backwards",
                        other.seq(),
                        record.seq()
                    ),
                ));
            }
            // `decision_refs` names decisions, but the first real corpus used
            // it to cite a *dead end* as the antecedent of a plan three
            // separate times — "this is what we're doing because that didn't
            // work" — which is a sound thing to want to say and has nowhere
            // else to go. Accepting DE here is the format yielding to observed
            // use; the field is misnamed rather than misused, and renaming it
            // to `refs` is an open question for 0.2. Anything else is still
            // worth flagging.
            if field == "decision_refs"
                && !matches!(other.type_(), RecordType::Dec | RecordType::De)
            {
                out.push(Diagnostic::warning(
                    record.line,
                    Some(record.id()),
                    format!(
                        "`decision_refs` points at `{target}`, which is a {} record; \
                         expected a DEC (or a DE as an antecedent)",
                        other.type_()
                    ),
                ));
            }
        }
    }
}

/// Events are well-formed and target a record in a state the event applies to.
fn check_events(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    let by_id: HashMap<&str, &Record> = doc.records().map(|r| (r.id(), r)).collect();

    for record in doc.records_by_seq() {
        if record.type_() != RecordType::Evt {
            if record.meta.event.is_some() || record.meta.target.is_some() {
                out.push(Diagnostic::warning(
                    record.line,
                    Some(record.id()),
                    "`event`/`target` are only meaningful on EVT records",
                ));
            }
            continue;
        }

        let Some(kind) = record.meta.event else {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                "EVT record has no `event` field",
            ));
            continue;
        };
        let Some(target_id) = record.meta.target.as_deref() else {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                "EVT record has no `target` field",
            ));
            continue;
        };
        let Some(target) = by_id.get(target_id) else {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                format!("`target` points at `{target_id}`, which does not exist"),
            ));
            continue;
        };
        if target.seq() >= record.seq() {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                format!(
                    "event targets `{target_id}` (seq {}), which is not earlier than the event (seq {})",
                    target.seq(),
                    record.seq()
                ),
            ));
        }

        let allowed = match kind {
            EventKind::Resolved | EventKind::Reopened => matches!(target.type_(), RecordType::De),
            EventKind::Superseded => matches!(target.type_(), RecordType::Dec),
            EventKind::Reviewed => true,
        };
        if !allowed {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                format!("`{kind}` cannot target a {} record", target.type_()),
            ));
        }

        if kind == EventKind::Superseded && record.meta.replacement.is_none() {
            out.push(Diagnostic::warning(
                record.line,
                Some(record.id()),
                "`superseded` should name the decision that replaces the target via `replacement`",
            ));
        }
        if kind == EventKind::Reviewed && record.meta.review_status.is_none() {
            out.push(Diagnostic::warning(
                record.line,
                Some(record.id()),
                "`reviewed` should carry a `review_status`",
            ));
        }
    }

    // Transition legality is the fold's answer, not a separate traversal.
    for (id, problem) in crate::fold::invalid_transitions(doc) {
        if let Some(record) = doc.record(&id) {
            out.push(Diagnostic::error(record.line, Some(&id), problem));
        }
    }
}

/// The promotion rule, enforced.
///
/// A dead end is negative knowledge someone stood behind. The runtime may
/// record that a command failed — that is a VER with `outcome: fail` — but it
/// may not conclude that an approach is dead. Without this, replay fills with
/// flaky-network noise and stops being worth reading, which is the failure
/// mode that would kill the format.
fn check_promotion_rule(doc: &ParsedDocument, out: &mut Vec<Diagnostic>) {
    for record in doc.records() {
        if record.type_() == RecordType::De && record.meta.source == Source::Runtime {
            out.push(Diagnostic::error(
                record.line,
                Some(record.id()),
                "a dead end may not have `source: runtime`; the runtime records a \
                 failed check as a VER with `outcome: fail`, and promoting it to a \
                 dead end requires an agent or human writing a diagnosis and an \
                 alternative",
            ));
        }

        // Not an error — an unsubstantiated dead end may be perfectly sound —
        // but a dead end citing no evidence is the shape a wrong one takes,
        // and a wrong dead end blocking a good approach is the worst failure
        // this format has.
        if record.type_() == RecordType::De && record.meta.evidence.is_empty() {
            out.push(Diagnostic::warning(
                record.line,
                Some(record.id()),
                "dead end cites no `evidence`; consider referencing the VER that failed",
            ));
        }
    }
}

/// Split `TYPE-rNN-NNNN` into its parts.
pub fn parse_id(id: &str) -> Option<(RecordType, &str, u32)> {
    let (prefix, rest) = id.split_once('-')?;
    let type_ = RecordType::from_prefix(prefix)?;
    let (run, num) = rest.split_once('-')?;
    if !run.starts_with('r') || run.len() < 2 || !run[1..].chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if num.is_empty() || !num.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some((type_, run, num.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_form() {
        assert!(matches!(
            parse_id("DEC-r01-0007"),
            Some((RecordType::Dec, "r01", 7))
        ));
        assert!(parse_id("DEC-01-0007").is_none(), "run must start with r");
        assert!(parse_id("NOPE-r01-0007").is_none());
        assert!(parse_id("DEC-r01").is_none());
        assert!(parse_id("DEC-r01-").is_none());
        // DE and DEC must not be confused for one another.
        assert!(matches!(
            parse_id("DE-r01-0039"),
            Some((RecordType::De, ..))
        ));
    }
}
