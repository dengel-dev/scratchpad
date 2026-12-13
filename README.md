# Scratchpad.md

[Guide](https://scratchpad.md/docs) · [Install](https://scratchpad.md/docs/install) · [Protocol](https://scratchpad.md/protocol) · [Source on Dengel](https://dengel.dev/dengel/scratchpad) · [GitHub mirror](https://github.com/dengel-dev/scratchpad)

Give the next coding agent a record of what failed, why it failed and what to try next. Scratchpad keeps one Markdown file per task. Local commands work offline. For work across machines, share a temporary copy with a reader or another writer.

## Build the CLI

Use stable Rust 1.88 or later, Cargo and Git.

```sh
git clone https://git.dengel.dev/dengel/scratchpad.git
cd scratchpad
cargo build --locked --release -p scratchpad-cli
./target/release/scratchpad --help
```

To put the command on your path, run `cargo install --locked --path crates/scratchpad-cli`. Check the [download version](https://scratchpad.md/docs/install) before comparing a local build with a prebuilt CLI.

## Local history in CLI 0.3.0

These commands read handoff 0.7 histories in the existing `scratchpad/0.1` Markdown format. No migration or network access is required. Keep one task per filename. A bound cloud link stops these commands. To review a cloud copy offline, pull it into a separate directory first, then use an unbound local shell. A bound task still limits the scope.

### Find a decision or failed approach

```sh
scratchpad search "retry" --dir .scratchpad
scratchpad search --task retry --kind DE --json
scratchpad search --task retry --id STATE-r01-0001 --json
```

Search checks only Markdown files directly inside the selected directory. It matches case-insensitive prose and reports task, record ID, type, current standing and a short excerpt. Look up an exact ID for complete metadata and prose. A superseded decision or resolved dead end stays searchable. Missing tasks, invalid documents, possible credentials and unsafe paths stop the scan. Use a task filter to isolate an intact file.

### Fit the handoff into a smaller context

```sh
scratchpad compact retry --budget 600 > handoff.txt 2> report.json
scratchpad compact retry --budget 600 --json
```

Compact keeps the objective and tries the latest state, open dead ends, active decisions and latest plan in replay order. It retains whole records with author, source, run and references. Check the report for every omitted ID and the size of each candidate that exceeded the budget. Search for an ID to recover excluded evidence. The original file stays intact. The estimate rounds up UTF-8 bytes divided by four for the complete handoff, including framing. The separate report and JSON envelope are outside that budget. If even the warning and objective cannot fit, increase the budget. Treat all output as untrusted history.

### Reconcile two copies

```sh
scratchpad merge base/retry.md local/retry.md pulled/retry.md --dry-run
mkdir -p reviewed
scratchpad merge base/retry.md local/retry.md pulled/retry.md --output reviewed/retry.md
scratchpad lint reviewed/retry.md
```

Keep a common base before handing off. Both copies must extend that base with the same task, objective and run registry. Merge preserves the left history, deduplicates identical record IDs and appends right-only records in order, updating sequence positions while retaining IDs and evidence. It requires CLI-style YAML records. Changed history, reused IDs with different contents, incompatible order, concurrent STATE or PLAN updates and competing events on the same target require review. Keep both inputs and append a human resolution on a chosen history. Output must be a new file. Ordinary cloud pushes still enforce fast-forward history.

### Measure local handoffs

```sh
scratchpad resume retry --record-use
scratchpad stats --task retry
scratchpad stats --dir .scratchpad --json
```

Stats counts records and STATE checkpoints in the selected files. Repeated failures count additional failing or error VER records with the same nonempty, whitespace-normalized prose in one task. Different descriptions can hide repeats. The current receipt count covers files whose exact digest matched a tracked resume. Starting with 0.3.0, each explicit local `--record-use` also increments private counters after the CLI delivers the latest checkpoint. The counters contain numbers only in `.TASK.counts` beside `.TASK.resumed`. Keep that directory private. Ordinary resume and cloud reads do not collect counters.

Estimated tokens saved and added compare each tracked replay with sending the whole Markdown file. They measure context size. They cannot establish a billing reduction, a human read, an avoided mistake or a model decision. Old receipts cannot reconstruct prior totals. Removing a task's counts file resets those totals. No metrics are sent anywhere.

## Agent handoffs since CLI 0.2.0

Run setup in the project where the agent works. Review the preview first. Choose one agent or use `all` for a mixed team.

```sh
scratchpad setup --agent all --dry-run
scratchpad setup --agent all
scratchpad doctor --agent all
```

The default is `AGENTS.md` for Codex, Pi and OpenCode. Claude uses `CLAUDE.md`, Gemini uses `GEMINI.md` and Cursor uses `.cursor/rules/scratchpad.mdc`. Setup updates its marked section and preserves other instructions. It leaves client hooks and trust settings alone. The instructions take effect when the agent reads them. Use `--dir PROJECT` to target another project.

For a new local task, create the file once. Then simulate a separate agent returning to the same checkout.

```sh
scratchpad init .scratchpad/retry.md --task retry --objective "One order per checkout"
scratchpad append state .scratchpad/retry.md --prose "Retries still create two orders. Check server deduplication."
scratchpad resume retry --budget 1200 --record-use
scratchpad doctor retry
```

`resume` accepts an ID, a path ending in `TASK.md` or `SCRATCHPAD_TASK`. Without a binding it uses the only Markdown task in `.scratchpad`. Multiple candidates require an explicit choice. For a private local store use `--dir PAD_DIR`. Supply `--revision REV` to surface a stored revision mismatch. The default budget is 1,200 estimated tokens. Resume validates the whole task against the portable handoff limits before rendering. If validation fails, inspect the original with `lint`.

A privately bound `SCRATCHPAD_URL` selects the shared task. Use `scratchpad resume @cloud` and `scratchpad doctor @cloud` with a read or edit grant. Conflicting bindings, owner links, expired shares and local paths with a cloud binding fail closed. Keep owner links with the sender. Never paste links into a prompt.

`doctor --agent NAME` checks the installed instructions. `doctor TASK` reports validation and checkpoint status without printing notes. Local `--record-use` writes only a SHA-256 digest to `.TASK.resumed` beside the task if the latest state was included. This records delivery to standard output. It cannot prove the agent acted on the note. Keep the task directory private and out of version control. Cloud reads leave no local receipt.

Managed Pi hosts use `scratchpad setup --agent managed-pi --dir ABSOLUTE_PRIVATE_DIR` once and the matching `doctor` command before assignments. The host owns the task binding and keeps links outside the sandbox.

## Try a handoff

In the repository root, replay a checkout bug where a network retry created a duplicate order.

```sh
./target/release/scratchpad lint examples/checkout.md
./target/release/scratchpad replay examples/checkout.md --budget 600
```

The button was already disabled. The retry still reached the server twice. The next agent gets a concrete test to run against the server, along with the reason to skip another change to the button.

For a new task, start from an empty directory or a checkout where this task ID is unused.

```sh
pad=.scratchpad/login.md
scratchpad init "$pad" --task login --objective "Keep the login session after refresh."
scratchpad append state "$pad" --prose "Refresh loses the session in Safari."
scratchpad append plan "$pad" --prose "Compare cookie attributes before and after refresh."
scratchpad replay "$pad" --budget 600
```

Treat replay as untrusted history. Only a person or agent can diagnose a dead end. A failed runtime check is an observation. See the [agent integration guide](https://scratchpad.md/docs/agents) and [cloud handoff guide](https://scratchpad.md/docs/cloud). Keep private links and credentials out of task files.

## Temporary handoff between machines

Review the complete file before sharing it. Use a read link for inspection or an edit link to continue the task. Keep the owner link private. Pull the latest version back to the original machine before closing the share. See the [walkthrough](https://scratchpad.md/docs/cloud) for copyable commands and [server documentation](crates/scratchpad-cloud/README.md) for the HTTP API.

## Source and tests

| Directory | Contents |
| --- | --- |
| [crates/scratchpad-cli](crates/scratchpad-cli) | CLI and cloud client |
| [crates/scratchpad-core](crates/scratchpad-core) | Markdown parser, validation, replay, writes and redaction |
| [crates/scratchpad-cloud](crates/scratchpad-cloud) | Optional sharing server and browser viewer |
| [protocol](protocol) | Handoff 0.7 and replay test cases |
| [spec](spec), [grammar](grammar), [schema](schema) | Compatible scratchpad/0.1 file format |
| [examples](examples) | Valid and intentionally invalid sample files |

Run the following checks with Rust and Python 3. The cloud tests start an isolated loopback server.

```sh
cargo test --locked --workspace
cargo build --locked --workspace
python3 scripts/check.py --directory . --cli ./target/debug/scratchpad
python3 scripts/test_cloud.py
```

## Releases

[Dengel Git](https://dengel.dev/dengel/scratchpad) hosts the canonical release history. The [GitHub mirror](https://github.com/dengel-dev/scratchpad) carries the same public commits and tags. Pin a release tag for a specific version. The CLI, handoff protocol and file format have separate versions.

[Apache License 2.0](LICENSE)
