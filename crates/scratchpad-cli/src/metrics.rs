//! Only explicit local --record-use calls persist counters. No event log.
use super::agents::{regular, replace};
use scratchpad_core::{replay::estimate_tokens, ParsedDocument, RecordType};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delivery {
    tracked_resumes: u64,
    estimated_tokens_saved: u64,
    estimated_tokens_added: u64,
}

fn path(file: &Path) -> PathBuf {
    file.with_file_name(format!(
        ".{}.counts",
        file.file_stem().unwrap().to_string_lossy()
    ))
}

fn read(file: &Path) -> Result<Delivery, String> {
    let p = path(file);
    if !regular(&p)? {
        return Ok(Delivery::default());
    }
    let err = "invalid local counters";
    if p.metadata().map_err(|_| err)?.len() > 512 {
        return Err(err.into());
    }
    serde_json::from_slice(&fs::read(p).map_err(|_| err)?).map_err(|_| err.into())
}

// Caller holds the task lock and has flushed a replay containing latest STATE.
pub(super) fn record(file: &Path, text: &str, rendered: &str) -> Result<(), String> {
    let mut counts = read(file)?;
    let full = estimate_tokens(text);
    let used = estimate_tokens(rendered);
    counts.tracked_resumes = counts.tracked_resumes.saturating_add(1);
    counts.estimated_tokens_saved = counts
        .estimated_tokens_saved
        .saturating_add(full.saturating_sub(used) as u64);
    counts.estimated_tokens_added = counts
        .estimated_tokens_added
        .saturating_add(used.saturating_sub(full) as u64);
    replace(
        &path(file),
        &serde_json::to_vec(&counts).map_err(|_| "cannot encode counters")?,
    )
}

#[derive(Default, Serialize)]
pub(super) struct Stats {
    tasks: u64,
    records: u64,
    checkpoints: u64,
    current_checkpoint_receipts: u64,
    failed_verifications: u64,
    repeated_failures: u64,
    #[serde(flatten)]
    delivery: Delivery,
}

impl Stats {
    pub fn add(&mut self, file: &Path, text: &str, doc: &ParsedDocument) -> Result<(), String> {
        let mut failed = HashSet::new();
        let mut checkpoint = false;
        self.tasks += 1;
        for r in doc.records_by_seq() {
            self.records += 1;
            if r.type_() == RecordType::State {
                self.checkpoints += 1;
                checkpoint = true;
            }
            if r.type_() == RecordType::Ver
                && matches!(r.meta.outcome.as_deref(), Some("fail" | "error"))
            {
                self.failed_verifications += 1;
                let key = r.prose.split_whitespace().collect::<Vec<_>>().join(" ");
                if !key.is_empty() && !failed.insert(key) {
                    self.repeated_failures += 1;
                }
            }
        }
        let receipt = file.with_file_name(format!(".{}.resumed", doc.front_matter.task_id));
        if checkpoint
            && regular(&receipt)?
            && receipt.metadata().is_ok_and(|m| m.len() == 32)
            && fs::read(receipt).is_ok_and(|b| {
                b == ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref()
            })
        {
            self.current_checkpoint_receipts += 1;
        }
        let counts = read(file)?;
        let d = &mut self.delivery;
        d.tracked_resumes = d.tracked_resumes.saturating_add(counts.tracked_resumes);
        d.estimated_tokens_saved = d
            .estimated_tokens_saved
            .saturating_add(counts.estimated_tokens_saved);
        d.estimated_tokens_added = d
            .estimated_tokens_added
            .saturating_add(counts.estimated_tokens_added);
        Ok(())
    }
}
