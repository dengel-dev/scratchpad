//! File-first Scratchpad CLI with explicit temporary handoffs.
mod agents;
mod cloud;
mod history;
mod hook;
mod integrations;
mod metrics;
mod sender;

use scratchpad_core::model::*;
use scratchpad_core::write::{self, NewRecord};
use scratchpad_core::{fold, parse, redact, replay, validate};
use std::io::Read;
use std::process::ExitCode;

const PROTOCOL_VERSION: &str = "0.7";

fn print_version() {
    println!(
        "scratchpad {} (Protocol {PROTOCOL_VERSION})",
        env!("CARGO_PKG_VERSION")
    );
}

const USAGE: &str = "\
scratchpad — append-only task-handoff records for agent runs

USAGE:
    scratchpad <COMMAND> [ARGS]

COMMANDS:
    setup [--agent auto|codex|claude|cursor|pi|gemini|opencode|all] [--dir PROJECT] [--dry-run]
        Detect Claude Code, Codex and pi, then install local hooks. Named agents install instructions.
    resume [TASK|FILE|@cloud] [--task ID] [--dir PAD_DIR] [--revision REV] [--budget N]
        Validate and replay the bound task, or the only local task. Default budget: 1200.
    doctor [TASK|FILE|@cloud] [--task ID] [--dir PAD_DIR]
    doctor --agent auto|NAME [--dir PROJECT]
        Inspect a task or check the installed agent instructions. Never prints notes.
    setup|doctor --agent managed-pi --dir ABSOLUTE_PRIVATE_DIR
        Provision or verify private host storage for the managed runner.

    init <file> --task <id> [--run r01] [--agent <name>] [--objective <text>]
        Create a scratchpad with all seven sections.

    lint <file> [--quiet]
        Check structure, ids, seq contiguity, references and events.
        Exits 1 if there are errors. --quiet prints nothing.

    append <dec|de|state|ver|plan> <file> [OPTIONS]
        Append a record. seq, id and created are assigned for you.

        --author <name>        who is writing (default: $USER)
        --source <s>           runtime | agent | human (default: agent)
        --prose <text>         body; omit to read from stdin
        --evidence <ids>       comma-separated record ids
        --refs <ids>           comma-separated DEC ids
        --status <s>           for de/state
        --outcome <o>          for ver: pass | fail | error

    event <resolved|reopened|superseded|reviewed> <file> --target <id> [OPTIONS]
        Append a status change.

        --replacement <id>     for superseded: the decision that replaces it
        --review-status <s>    for reviewed: accepted | rejected | ...
        --author <name>, --source <s>, --prose <text>

    replay <file> [--budget <n>] [--revision <rev>]
        Render prior context for the next run, within a token budget.

    search [TEXT] [--dir PAD_DIR] [--task ID] [--kind TYPE] [--id RECORD] [--json]
    compact TASK|FILE [--dir PAD_DIR] [--budget N] [--json]
    merge BASE LEFT RIGHT (--dry-run | --output NEW.md)
    stats [--dir PAD_DIR] [--task ID] [--json]
        Offline only. Track local delivery counts with resume --record-use.

    summary <file>
        Print a one-screen summary: the objective, the open dead ends, and
        the last run. Reads only the file it is given.

HANDOFF:
    share [TASK|FILE] [--ttl 24h] [--edit | --json]
        Upload one reviewed file. Print a private read link, or --edit to write.
        --json returns all grants instead of remembering the owner locally.
    create --cloud --task <id> [--agent <name>] [--run r01] [--objective <text>] [--ttl 24h] [--json]
    pull [TASK|FILE]                 Bring a share back to its original file.
    pull <link> [--dir .scratchpad] [--update]
    push .scratchpad/<task>.md <edit-link>
    close [TASK|FILE|owner-link]

Use @cloud with SCRATCHPAD_URL set privately, or a full link in place of
<file> for lint, summary, replay, append and event. Keep links out of logs.
Pull before expiry (1s to 7d). Push and pull --update only fast-forward.

A dead end may not have `source: runtime`. A failed command is a `ver` with
`--outcome fail`; promoting it to a dead end takes an agent or a human writing
a diagnosis and an alternative. That rule is what keeps replay worth reading.

Docs: https://scratchpad.md
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print!("{USAGE}");
        return Ok(ExitCode::from(2));
    };

    match cmd {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(ExitCode::SUCCESS)
        }
        "-V" | "--version" | "version" => {
            print_version();
            Ok(ExitCode::SUCCESS)
        }
        "share" | "create" | "pull" | "push" | "close" => cloud::run(cmd, &args[1..]),
        "hook" => hook::run(&args[1..]),
        "setup" | "resume" | "doctor" => agents::run(cmd, &args[1..]),
        "search" | "compact" | "merge" | "stats" => history::run(cmd, &args[1..]),
        "init" => cmd_init(&args[1..]),
        "lint" => cmd_lint(&args[1..]),
        "append" => cmd_append(&args[1..]),
        "event" => cmd_event(&args[1..]),
        "replay" => cmd_replay(&args[1..]),
        "summary" => cmd_summary(&args[1..]),
        _ => Err("unknown command, try `scratchpad --help`".into()),
    }
}

// ── argument helpers ────────────────────────────────────────────────────────

/// Value-less flags take no following argument. Everything not in this set
/// remains a `--name value` pair, so a typo in a value flag still fails
/// loudly rather than being swallowed as a boolean.
const VALUE_LESS_FLAGS: &[&str] = &[
    "quiet",
    "json",
    "cloud",
    "update",
    "edit",
    "dry-run",
    "helper",
    "record-use",
];

/// Split positionals from `--flag value` pairs, except for the known
/// value-less flags above, which stand alone.
struct Args {
    positional: Vec<String>,
    flags: Vec<(String, String)>,
}

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut positional = Vec::new();
    let mut flags = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if let Some(name) = a.strip_prefix("--") {
            let (name, value) = match name.split_once('=') {
                Some((n, _)) if VALUE_LESS_FLAGS.contains(&n) => {
                    return Err(format!("--{n} takes no value"))
                }
                Some((n, v)) => (n.to_string(), v.to_string()),
                None if VALUE_LESS_FLAGS.contains(&name) => {
                    // The flag is a presence marker; it consumes no argument.
                    (name.to_string(), String::new())
                }
                None => {
                    let v = args
                        .get(i + 1)
                        .ok_or_else(|| format!("`--{name}` needs a value"))?;
                    i += 1;
                    (name.to_string(), v.clone())
                }
            };
            flags.push((name, value));
        } else {
            positional.push(a.clone());
        }
        i += 1;
    }
    Ok(Args { positional, flags })
}

impl Args {
    fn get(&self, name: &str) -> Option<&str> {
        self.flags
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
    fn has(&self, name: &str) -> bool {
        self.flags.iter().any(|(n, _)| n == name)
    }
    fn list(&self, name: &str) -> Vec<String> {
        self.get(name)
            .map(|v| {
                v.split(',')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    }
    fn pos(&self, i: usize, what: &str) -> Result<&str, String> {
        self.positional
            .get(i)
            .map(String::as_str)
            .ok_or_else(|| format!("missing {what}"))
    }
}

fn read_file(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn write_file(path: &str, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {path}: {e}"))
}

fn read_prose(args: &Args) -> Result<String, String> {
    if let Some(p) = args.get("prose") {
        return Ok(p.to_string());
    }
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| format!("cannot read prose from stdin: {e}"))?;
    Ok(buf)
}

fn source_from(args: &Args) -> Result<Source, String> {
    match args.get("source").unwrap_or("agent") {
        "runtime" => Ok(Source::Runtime),
        "agent" => Ok(Source::Agent),
        "human" => Ok(Source::Human),
        other => Err(format!(
            "`--source {other}` is not one of runtime | agent | human"
        )),
    }
}

fn author_from(args: &Args) -> String {
    args.get("author")
        .map(String::from)
        .or_else(|| std::env::var("USER").ok())
        .unwrap_or_else(|| "unknown".into())
}

// ── commands ────────────────────────────────────────────────────────────────

fn cmd_init(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let path = a.pos(0, "a file path")?;
    if cloud::remote(path) || a.has("cloud") {
        return Err("use create --cloud to start a shared task".into());
    }
    let task = a
        .get("task")
        .ok_or("`--task <id>` is required: a scratchpad is per task")?;

    if std::path::Path::new(path).exists() {
        return Err(format!(
            "{path} already exists; a scratchpad is append-only and is never overwritten"
        ));
    }
    if let Some(dir) = std::path::Path::new(path).parent() {
        if !dir.as_os_str().is_empty() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {dir:?}: {e}"))?;
        }
    }

    let text = write::scaffold(
        task,
        a.get("run").unwrap_or("r01"),
        a.get("agent").unwrap_or(&author_from(&a)),
        a.get("objective").unwrap_or(""),
    );
    write_file(path, &text)?;
    println!("created {path} (Protocol {PROTOCOL_VERSION})");
    if a.get("objective").is_none() {
        println!(
            "note: write the Objective section before the first record — replay leads with it"
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_lint(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let path = a.pos(0, "a file path")?;
    let text = cloud::Input::load(path)?.text;
    let path = cloud::label(path);

    let mut doc = parse::parse(&text).map_err(|e| e.to_string())?;
    validate::validate(&mut doc);

    let quiet = a.has("quiet");

    let mut errors = 0;
    let mut warnings = 0;
    for d in &doc.diagnostics {
        match d.severity {
            Severity::Error => errors += 1,
            Severity::Warning => warnings += 1,
        }
        if !quiet {
            println!("{path}:{d}");
        }
    }

    let records = doc.records().count();
    if !quiet {
        if errors == 0 && warnings == 0 {
            println!("{path}: ok — {records} records, no findings");
        } else {
            println!("{path}: {records} records, {errors} error(s), {warnings} warning(s)");
        }
    }

    Ok(if errors > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

fn cmd_append(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let kind = a.pos(0, "a record type (dec|de|state|ver|plan)")?;
    let path = a.pos(1, "a file path")?;

    let type_ = match kind {
        "dec" => RecordType::Dec,
        "de" => RecordType::De,
        "state" => RecordType::State,
        "ver" => RecordType::Ver,
        "plan" => RecordType::Plan,
        "evt" => {
            return Err("use `scratchpad event <kind>` to append an event, not `append evt`".into())
        }
        other => {
            return Err(format!(
                "`{other}` is not one of dec | de | state | ver | plan"
            ))
        }
    };

    let source = source_from(&a)?;

    // Refused here as well as in validation, because this is the path a
    // runtime integration takes. A rule enforced only by a linter is a rule
    // enforced only when someone runs the linter.
    if type_ == RecordType::De && source == Source::Runtime {
        return Err("a dead end may not have `source: runtime`.\n  \
             A failed command is a verification: `scratchpad append ver --outcome fail`.\n  \
             Promoting it to a dead end needs an agent or human writing a diagnosis and \
             an alternative, citing that VER as --evidence."
            .into());
    }
    if type_ == RecordType::Ver && a.get("outcome").is_none() {
        return Err("`--outcome <pass|fail|error>` is required for a ver record".into());
    }

    let mut new = NewRecord::new(type_, author_from(&a), source);
    new.prose = read_prose(&a)?;
    new.evidence = a.list("evidence");
    new.decision_refs = a.list("refs");
    new.status = a.get("status").map(String::from);
    new.outcome = a.get("outcome").map(String::from);
    new.run_id = a.get("run").map(String::from);

    if new.prose.trim().is_empty() {
        return Err("a record needs a body; pass --prose or pipe it on stdin".into());
    }

    commit(path, &new, cloud::Input::load(path)?)
}

fn cmd_event(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let kind = a.pos(0, "an event kind (resolved|reopened|superseded|reviewed)")?;
    let path = a.pos(1, "a file path")?;

    let event = match kind {
        "resolved" => EventKind::Resolved,
        "reopened" => EventKind::Reopened,
        "superseded" => EventKind::Superseded,
        "reviewed" => EventKind::Reviewed,
        other => {
            return Err(format!(
                "`{other}` is not one of resolved | reopened | superseded | reviewed"
            ))
        }
    };
    let target = a
        .get("target")
        .ok_or("`--target <id>` is required: an event always targets a record")?;

    if event == EventKind::Superseded && a.get("replacement").is_none() {
        return Err(
            "`--replacement <id>` is required for superseded: a decision is replaced by \
             another, and a superseded decision with no successor leaves the next run \
             with no guidance at all"
                .into(),
        );
    }

    let mut new = NewRecord::new(RecordType::Evt, author_from(&a), source_from(&a)?);
    new.event = Some(event);
    new.target = Some(target.to_string());
    new.replacement = a.get("replacement").map(String::from);
    new.review_status = a.get("review-status").map(String::from);
    new.run_id = a.get("run").map(String::from);
    new.prose = match a.get("prose") {
        Some(p) => p.to_string(),
        None => read_prose(&a).unwrap_or_default(),
    };

    // Reject an illegal transition before writing rather than after: an
    // append-only file cannot take the record back.
    let input = cloud::Input::load(path)?;
    let text = &input.text;
    let doc = parse::parse(text).map_err(|e| e.to_string())?;
    let states = fold::fold(&doc);
    let Some(target_record) = doc.record(target) else {
        return Err(format!(
            "`{target}` is not a record in {}",
            cloud::label(path)
        ));
    };
    let state = fold::state_of(&states, target);
    let legal = match event {
        EventKind::Resolved => state == fold::State::Active,
        EventKind::Reopened => state == fold::State::Resolved,
        EventKind::Superseded => state == fold::State::Active,
        EventKind::Reviewed => true,
    };
    if !legal {
        return Err(format!(
            "`{kind}` is not legal for {target}, which is currently `{}`",
            state.as_str()
        ));
    }
    let type_ok = match event {
        EventKind::Resolved | EventKind::Reopened => target_record.type_() == RecordType::De,
        EventKind::Superseded => target_record.type_() == RecordType::Dec,
        EventKind::Reviewed => true,
    };
    if !type_ok {
        return Err(format!(
            "`{kind}` cannot target a {} record",
            target_record.type_()
        ));
    }

    commit(path, &new, input)
}

fn commit(path: &str, new: &NewRecord, input: cloud::Input) -> Result<ExitCode, String> {
    let text = &input.text;
    let written = write::append(text, new).map_err(|e| e.to_string())?;

    // Validate the result before it reaches disk. An append-only file makes a
    // bad write permanent, so the cheap check happens while it is still cheap.
    let mut doc = parse::parse(&written.text).map_err(|e| format!("refusing to write: {e}"))?;
    validate::validate(&mut doc);
    let errors: Vec<&Diagnostic> = doc
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    if !errors.is_empty() {
        let before = {
            let mut d = parse::parse(text).map_err(|e| e.to_string())?;
            validate::validate(&mut d);
            d.diagnostics
                .iter()
                .filter(|x| x.severity == Severity::Error)
                .count()
        };
        if errors.len() > before {
            return Err(format!(
                "refusing to write: the result would not validate\n  {}",
                errors
                    .iter()
                    .map(|d| d.to_string())
                    .collect::<Vec<_>>()
                    .join("\n  ")
            ));
        }
    }

    input.save(path, &written.text)?;

    println!("{} (seq {})", written.id, written.seq);
    for hit in &written.redactions {
        eprintln!(
            "redacted: {} at byte {} — replaced with [REDACTED:{}]",
            hit.kind, hit.at, hit.kind
        );
    }
    Ok(ExitCode::SUCCESS)
}

fn cmd_replay(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let path = a.pos(0, "a file path")?;
    let text = cloud::Input::load(path)?.text;
    let path = cloud::label(path);

    let mut doc = parse::parse(&text).map_err(|e| e.to_string())?;
    validate::validate(&mut doc);

    let budget = match a.get("budget") {
        Some(b) => Some(
            b.parse::<usize>()
                .map_err(|_| format!("`--budget {b}` is not a number"))?,
        ),
        None => None,
    };

    let out = replay::replay(
        &doc,
        &replay::Options {
            budget,
            current_revision: a.get("revision").map(String::from),
        },
    );
    print!("{}", out.render());

    // Findings go to stderr so they never contaminate the injected context.
    if doc.has_errors() {
        eprintln!(
            "\nwarning: {} has validation errors; replayed anyway. Run `scratchpad lint {}`.",
            path, path
        );
    }
    for o in &out.omitted {
        eprintln!("omitted for budget: {}", o.id);
    }
    Ok(ExitCode::SUCCESS)
}

/// `summary <file>` — the objective, the open dead ends, and the last run.
///
/// Three sections, always all three, always in this order, so the output is
/// the same shape for every file and a reader learns where to look once.
/// A section with nothing in it says so rather than disappearing: a missing
/// heading reads as "this file has no dead ends section", and the thing worth
/// knowing is "this file has no *open* dead ends".
///
/// Everything below is read from `scratchpad_core`'s own parse, validation and
/// fold. There is no second reader of the format here, and a file the parser
/// rejects is an error rather than a best-effort summary — whether a dead end
/// is open is a folded fact, and a line-scanner would have to guess it.
fn cmd_summary(args: &[String]) -> Result<ExitCode, String> {
    let a = parse_args(args)?;
    let path = a.pos(0, "a file path")?;
    let text = cloud::Input::load(path)?.text;
    let path = cloud::label(path);

    let mut doc = parse::parse(&text).map_err(|e| e.to_string())?;
    validate::validate(&mut doc);
    let states = fold::fold(&doc);

    println!("Objective");
    let objective = doc.objective();
    if objective.is_empty() {
        println!("  (none recorded)");
    } else {
        for line in objective.lines() {
            println!("  {line}");
        }
    }

    println!();
    println!("Open dead ends");
    let open = fold::active_dead_ends(&doc, &states);
    if open.is_empty() {
        println!("  none open");
    } else {
        for record in &open {
            println!("  {}  {}", record.id(), first_line(&record.prose));
        }
    }

    println!();
    println!("Last run");
    match doc.front_matter.runs.last() {
        None => println!("  no run recorded"),
        Some(run) => {
            println!("  {}  agent {}", run.id, run.agent);
            if let Some(started) = &run.started {
                println!("  started {started}");
            }
            match &run.ended {
                Some(ended) => println!("  ended   {ended}"),
                None => println!("  ended   (still open)"),
            }
        }
    }

    // Findings go to stderr, exactly as `replay` sends them there: a summary a
    // human pipes somewhere must not gain lines the file did not say.
    if doc.has_errors() {
        eprintln!(
            "\nwarning: {} has validation errors; summarized anyway. Run `scratchpad lint {}`.",
            path, path
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// The first non-empty line of a record's prose, for a one-line listing.
///
/// Prose is untrusted text written by an earlier run, so it is never
/// interpreted — only cut at the first newline and, if it is long, at a
/// character boundary with an ellipsis that says the cut happened.
fn first_line(prose: &str) -> String {
    let line = prose
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut out = String::new();
    for (count, ch) in line.chars().enumerate() {
        if count == 68 {
            out.push('\u{2026}');
            break;
        }
        out.push(ch);
    }
    out
}

/// Re-exported so the binary's redaction path is exercised by tests.
#[allow(dead_code)]
fn _redact_is_linked(s: &str) -> String {
    redact::redact(s).0
}
