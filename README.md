# Scratchpad.md

[Guide](https://scratchpad.md/docs) · [Install](https://scratchpad.md/docs/install) · [Protocol](https://scratchpad.md/protocol) · [Source on Dengel](https://dengel.dev/dengel/scratchpad) · [GitHub mirror](https://github.com/dengel-dev/scratchpad)

Give the next coding agent a record of what failed, why it failed and what to try next. Scratchpad keeps one Markdown file per task. Local commands work offline. For work across machines, share a temporary copy with a reader or another writer.

## Build the CLI

Use stable Rust 1.88 or later, Cargo and Git.

```sh
git clone --branch v0.1.0 https://git.dengel.dev/dengel/scratchpad.git
cd scratchpad
cargo build --locked --release -p scratchpad
./target/release/scratchpad --help
```

To put the command on your path, run `cargo install --locked --path crates/scratchpad-cli`. The prebuilt [macOS and Linux downloads](https://scratchpad.md/docs/install) use the same Rust sources and lockfile.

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
| [protocol](protocol) | Handoff 0.2 and replay test cases |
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
