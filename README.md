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

## Agent handoffs in CLI 0.2.0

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
