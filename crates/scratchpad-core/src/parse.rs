//! Markdown → [`ParsedDocument`].
//!
//! The scanner is fence-aware everywhere, which is the whole difficulty. A
//! record is a `###` heading, then one fenced ```yaml block, then prose — and
//! that prose routinely contains fenced code blocks of its own, which may
//! themselves contain lines starting with `###` or `## `. A parser that scans
//! for "the next fence" or "the next heading" without tracking whether it is
//! currently inside a fence will mis-split those records.
//!
//! So: [`FenceState`] is consulted before any line is treated as structural,
//! and a closing fence must be at least as long as the one that opened it
//! (CommonMark's rule, and the reason nested examples can be written at all).

use crate::model::*;

/// Tracks whether the scanner is inside a fenced block, and which fence opened
/// it. A fence closes only on a run of the same character, at least as long.
#[derive(Debug, Default, Clone, Copy)]
struct FenceState {
    open: Option<(char, usize)>,
}

impl FenceState {
    fn inside(&self) -> bool {
        self.open.is_some()
    }

    /// Feed one line. Returns true if the line was itself a fence delimiter.
    fn feed(&mut self, line: &str) -> bool {
        let Some((ch, len, info)) = parse_fence(line) else {
            return false;
        };
        match self.open {
            // Closing: same char, at least as long, and no info string.
            Some((open_ch, open_len)) => {
                if ch == open_ch && len >= open_len && info.is_empty() {
                    self.open = None;
                    true
                } else {
                    false
                }
            }
            None => {
                self.open = Some((ch, len));
                true
            }
        }
    }
}

/// A fence line: run of >=3 backticks or tildes, then an optional info string.
fn parse_fence(line: &str) -> Option<(char, usize, &str)> {
    let t = line.trim_start();
    // More than three leading spaces makes it an indented code block, not a fence.
    if line.len() - t.len() > 3 {
        return None;
    }
    let ch = t.chars().next()?;
    if ch != '`' && ch != '~' {
        return None;
    }
    let len = t.chars().take_while(|&c| c == ch).count();
    if len < 3 {
        return None;
    }
    let info = t[len..].trim();
    // A backtick fence's info string may not itself contain a backtick.
    if ch == '`' && info.contains('`') {
        return None;
    }
    Some((ch, len, info))
}

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("missing YAML front matter: the document must open with a `---` line")]
    NoFrontMatter,
    #[error("unterminated YAML front matter: no closing `---`")]
    UnterminatedFrontMatter,
    #[error("front matter is not valid YAML: {0}")]
    FrontMatterYaml(#[from] serde_yaml::Error),
}

/// Parse a SCRATCHPAD document.
///
/// Returns `Err` only when the front matter is unusable — without it there is
/// no document. Everything else is reported as a diagnostic, and malformed
/// records are retained as [`InvalidRecord`] rather than dropped.
pub fn parse(input: &str) -> Result<ParsedDocument, ParseError> {
    parse_document(input, false)
}

// Shared documents are supplied by anonymous writers. Disable YAML anchors
// before deserializing metadata, while still allowing arbitrary Markdown prose.
pub(crate) fn parse_document(input: &str, shared: bool) -> Result<ParsedDocument, ParseError> {
    let lines: Vec<&str> = input.lines().collect();
    let mut diagnostics = Vec::new();

    let (front_matter, mut i) = parse_front_matter(&lines, shared)?;

    if front_matter.spec.is_none() {
        diagnostics.push(Diagnostic::warning(
            1,
            None,
            format!(
                "front matter has no `spec` field; this document predates versioning. \
                 Writers should stamp `spec: {SPEC_VERSION}`"
            ),
        ));
    }

    let mut sections: Vec<Section> = Vec::new();
    let mut invalid_records: Vec<InvalidRecord> = Vec::new();
    let mut fence = FenceState::default();

    while i < lines.len() {
        let line = lines[i];

        if fence.inside() {
            fence.feed(line);
            push_line(&mut sections, line);
            i += 1;
            continue;
        }
        if fence.feed(line) {
            push_line(&mut sections, line);
            i += 1;
            continue;
        }

        if let Some(heading) = line
            .strip_prefix("## ")
            .filter(|_| !line.starts_with("###"))
        {
            match SectionKind::from_heading(heading) {
                Some(kind) => {
                    if sections.iter().any(|s| s.kind == kind) {
                        diagnostics.push(Diagnostic::error(
                            i + 1,
                            None,
                            format!("duplicate section `{}`", kind.heading()),
                        ));
                    }
                    sections.push(Section {
                        kind,
                        prose: String::new(),
                        records: Vec::new(),
                        line: i + 1,
                    });
                }
                None => diagnostics.push(Diagnostic::warning(
                    i + 1,
                    None,
                    format!(
                        "unknown section `{}`; contents are preserved but ignored",
                        heading.trim()
                    ),
                )),
            }
            i += 1;
            continue;
        }

        if let Some(heading) = line.strip_prefix("### ") {
            let heading = heading.trim().to_string();
            let start = i + 1;
            let Some(section) = sections.last_mut() else {
                diagnostics.push(Diagnostic::error(
                    start,
                    Some(&heading),
                    "record appears before any section heading",
                ));
                i += 1;
                continue;
            };
            let section_kind = section.kind;

            let (consumed, outcome) = parse_record(&lines, i, section_kind, &heading, shared);
            i = consumed;
            match outcome {
                Ok(record) => sections.last_mut().unwrap().records.push(record),
                Err(invalid) => invalid_records.push(invalid),
            }
            continue;
        }

        push_line(&mut sections, line);
        i += 1;
    }

    if fence.inside() {
        diagnostics.push(Diagnostic::error(
            lines.len(),
            None,
            "document ends inside an unclosed fenced block",
        ));
    }

    for inv in &invalid_records {
        diagnostics.push(Diagnostic::error(
            inv.line,
            Some(&inv.heading),
            inv.reason.clone(),
        ));
    }

    Ok(ParsedDocument {
        front_matter,
        sections,
        invalid_records,
        diagnostics,
    })
}

/// Append a non-structural line to whatever is currently open: the newest
/// record's prose, else the current section's prose. Lines before the first
/// section are dropped — they belong to no section by definition.
fn push_line(sections: &mut [Section], line: &str) {
    if let Some(section) = sections.last_mut() {
        if let Some(record) = section.records.last_mut() {
            record.prose.push_str(line);
            record.prose.push('\n');
        } else {
            section.prose.push_str(line);
            section.prose.push('\n');
        }
    }
}

/// Parse one record starting at the `###` heading on line `start`.
///
/// Returns the index of the first line *after* the YAML block; prose is
/// collected by the main loop, which already handles fences. Consuming only
/// through the fence keeps a single implementation of prose accumulation.
fn parse_record(
    lines: &[&str],
    start: usize,
    section: SectionKind,
    heading: &str,
    shared: bool,
) -> (usize, Result<Record, InvalidRecord>) {
    let heading_line = start + 1;
    let mut i = start + 1;

    while i < lines.len() && lines[i].trim().is_empty() {
        i += 1;
    }

    let fence_open = i;
    let Some((ch, len, info)) = lines.get(i).and_then(|l| parse_fence(l)) else {
        return (
            i,
            Err(InvalidRecord {
                heading: heading.to_string(),
                raw: lines[start..i].join("\n"),
                section,
                line: heading_line,
                reason: "record heading is not followed by a fenced yaml block".into(),
            }),
        );
    };
    if info != "yaml" {
        // A block tagged `json`, untagged, or tagged anything else is a
        // structural error on this record — the machine record is YAML by
        // definition, and guessing at an untagged block is how a parser starts
        // silently accepting things the format does not permit.
        return (
            i + 1,
            Err(InvalidRecord {
                heading: heading.to_string(),
                raw: lines[start..=i].join("\n"),
                section,
                line: heading_line,
                reason: format!(
                    "record's fenced block is tagged `{}`, expected `yaml`",
                    if info.is_empty() { "(none)" } else { info }
                ),
            }),
        );
    }

    // Read to this fence's own close: same char, at least as long, no info.
    let body_start = fence_open + 1;
    let mut j = body_start;
    let mut close = None;
    while j < lines.len() {
        if let Some((c, l, inf)) = parse_fence(lines[j]) {
            if c == ch && l >= len && inf.is_empty() {
                close = Some(j);
                break;
            }
        }
        j += 1;
    }
    let Some(close) = close else {
        return (
            lines.len(),
            Err(InvalidRecord {
                heading: heading.to_string(),
                raw: lines[start..].join("\n"),
                section,
                line: heading_line,
                reason: "record's yaml block is never closed".into(),
            }),
        );
    };

    let yaml = lines[body_start..close].join("\n");
    let meta: RecordMeta = match metadata(&yaml, shared) {
        Ok(m) => m,
        Err(e) => {
            return (
                close + 1,
                Err(InvalidRecord {
                    heading: heading.to_string(),
                    raw: lines[start..=close].join("\n"),
                    section,
                    line: heading_line,
                    reason: format!("record yaml is invalid: {e}"),
                }),
            );
        }
    };

    (
        close + 1,
        Ok(Record {
            heading: heading.to_string(),
            meta,
            prose: String::new(),
            section,
            line: heading_line,
        }),
    )
}

fn metadata<T: serde::de::DeserializeOwned>(
    yaml: &str,
    shared: bool,
) -> Result<T, serde_yaml::Error> {
    if shared && yaml.contains('&') {
        return Err(serde::de::Error::custom(
            "ampersand in shared YAML metadata",
        ));
    }
    serde_yaml::from_str(yaml)
}

fn parse_front_matter(lines: &[&str], shared: bool) -> Result<(FrontMatter, usize), ParseError> {
    if lines.first().map(|l| l.trim()) != Some("---") {
        return Err(ParseError::NoFrontMatter);
    }
    let end = lines
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, l)| l.trim() == "---")
        .map(|(i, _)| i)
        .ok_or(ParseError::UnterminatedFrontMatter)?;
    let yaml = lines[1..end].join("\n");
    let fm: FrontMatter = metadata(&yaml, shared)?;
    Ok((fm, end + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fence_requires_three_and_tracks_its_own_length() {
        assert!(parse_fence("```yaml").is_some());
        assert!(parse_fence("``").is_none());
        assert_eq!(parse_fence("````").map(|f| f.1), Some(4));
        // A shorter run cannot close a longer fence.
        let mut f = FenceState::default();
        f.feed("````yaml");
        f.feed("```");
        assert!(f.inside(), "a 3-tick run must not close a 4-tick fence");
        f.feed("````");
        assert!(!f.inside());
    }

    #[test]
    fn info_string_only_opens_never_closes() {
        let mut f = FenceState::default();
        f.feed("```yaml");
        f.feed("```rust");
        assert!(
            f.inside(),
            "a fence with an info string cannot close another"
        );
    }
}
