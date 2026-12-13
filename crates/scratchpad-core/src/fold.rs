//! Effective state, folded from events.
//!
//! No record stores whether it is still in force. A dead end's `status: active`
//! field is the author's claim at the time of writing; the answer is computed
//! by walking the events that target it, in `seq` order. Since events always
//! have a higher `seq` than their target, one forward pass suffices.
//!
//! Invalid transitions — resolving an already-resolved dead end, superseding a
//! superseded decision — are **retained and skipped**, not rejected. Nothing
//! chains off a transition, so skipping one has no downstream effect, and
//! deleting history to satisfy a state machine would defeat the point of an
//! append-only record.

use crate::model::*;
use std::collections::HashMap;

/// The effective state of a record after its events are applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// In force: an applicable dead end, a decision that still stands.
    Active,
    /// A dead end that no longer applies. May be reopened.
    Resolved,
    /// A decision replaced by a later one. Terminal.
    Superseded,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::Active => "active",
            State::Resolved => "resolved",
            State::Superseded => "superseded",
        }
    }
}

/// The folded view of one record.
#[derive(Debug, Clone)]
pub struct Folded {
    pub state: State,
    /// Latest `review_status` from a `reviewed` event, if any.
    pub review: Option<String>,
    /// For a superseded decision: what replaced it.
    pub replaced_by: Option<String>,
    /// IDs of events applied to this record, in `seq` order.
    pub events: Vec<String>,
}

impl Default for Folded {
    fn default() -> Self {
        Folded {
            state: State::Active,
            review: None,
            replaced_by: None,
            events: Vec::new(),
        }
    }
}

/// Fold every record's events. Records with no events come back `Active`.
pub fn fold(doc: &ParsedDocument) -> HashMap<String, Folded> {
    fold_inner(doc).0
}

/// Events whose transition was not legal from the target's state at the time.
/// Returned as `(event_id, explanation)`.
pub fn invalid_transitions(doc: &ParsedDocument) -> Vec<(String, String)> {
    fold_inner(doc).1
}

fn fold_inner(doc: &ParsedDocument) -> (HashMap<String, Folded>, Vec<(String, String)>) {
    let mut states: HashMap<String, Folded> = HashMap::new();
    let mut invalid = Vec::new();

    for record in doc.records_by_seq() {
        if record.type_() != RecordType::Evt {
            states.entry(record.id().to_string()).or_default();
            continue;
        }

        let (Some(kind), Some(target_id)) = (record.meta.event, record.meta.target.as_deref())
        else {
            continue; // structural problem; check_events reports it
        };
        // A target that does not exist is reported by validation, not here.
        if doc.record(target_id).is_none() {
            continue;
        }

        let entry = states.entry(target_id.to_string()).or_default();
        let from = entry.state;

        let to = match (kind, from) {
            (EventKind::Reviewed, _) => {
                entry.review = record.meta.review_status.clone();
                entry.events.push(record.id().to_string());
                continue;
            }
            (EventKind::Resolved, State::Active) => State::Resolved,
            (EventKind::Reopened, State::Resolved) => State::Active,
            (EventKind::Superseded, State::Active) => State::Superseded,
            (kind, from) => {
                invalid.push((
                    record.id().to_string(),
                    format!(
                        "`{kind}` is not a legal transition from `{}` for `{target_id}`; \
                         the event is retained and skipped",
                        from.as_str()
                    ),
                ));
                continue;
            }
        };

        entry.state = to;
        if kind == EventKind::Superseded {
            entry.replaced_by = record.meta.replacement.clone();
        }
        entry.events.push(record.id().to_string());
    }

    (states, invalid)
}

/// State of one record. `Active` when nothing has targeted it.
pub fn state_of(states: &HashMap<String, Folded>, id: &str) -> State {
    states.get(id).map(|f| f.state).unwrap_or(State::Active)
}

/// Active dead ends, newest first — the order replay wants, because the most
/// recently learned constraint is the one most likely to still bite.
pub fn active_dead_ends<'a>(
    doc: &'a ParsedDocument,
    states: &HashMap<String, Folded>,
) -> Vec<&'a Record> {
    let mut v: Vec<&Record> = doc
        .records()
        .filter(|r| r.type_() == RecordType::De)
        .filter(|r| state_of(states, r.id()) == State::Active)
        .collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.seq()));
    v
}

/// Decisions still in force, oldest first — they read as a narrative.
pub fn active_decisions<'a>(
    doc: &'a ParsedDocument,
    states: &HashMap<String, Folded>,
) -> Vec<&'a Record> {
    let mut v: Vec<&Record> = doc
        .records()
        .filter(|r| r.type_() == RecordType::Dec)
        .filter(|r| state_of(states, r.id()) == State::Active)
        .collect();
    v.sort_by_key(|r| r.seq());
    v
}

/// The latest record of a type — how STATE and PLAN work: latest wins.
pub fn latest(doc: &ParsedDocument, type_: RecordType) -> Option<&Record> {
    doc.records()
        .filter(|r| r.type_() == type_)
        .max_by_key(|r| r.seq())
}
