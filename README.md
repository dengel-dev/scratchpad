# SCRATCHPAD.md

An open protocol for carrying a coding task across sessions. A single append-only Markdown file tells the same agent or a different one what failed, why, and what to try next. Replay selects typed records within an estimated token budget. The file works offline.

[![Watch the 37-second Claude Code to Codex handoff](https://scratchpad.md/handoff.png)](https://scratchpad.md/handoff.mp4)

**[Watch the 37-second handoff](https://scratchpad.md/handoff.mp4)** · [Transcript](docs/handoff.txt) · [Actual task file](examples/runs/encoding.md) · [Protocol 0.7](protocol/0.7.md)

Claude Code tries changing an environment variable. The checker still fails. Claude records why, then the script kills its session. In a clean workspace Codex replays the file, changes one argument and gets all 11 cases passing. The video condenses the run log. The script checks observable actions, including whether the failed setting recurs in the shell commands.

## Install

On macOS or Linux, run these commands in your project.

```sh
curl -fsSL https://scratchpad.md/install.sh | sh
scratchpad setup
```

Restart Claude Code, Codex or pi. Review any prompts, including both hooks under `/hooks` in Codex. If your shell cannot find Scratchpad, run `~/.local/bin/scratchpad setup`. [How the integrations work](#automatic-agent-setup).

From a checkout, you can run the included installer and add its directory to this shell in one step.

```sh
sh install.sh && export PATH="$HOME/.local/bin:$PATH"
```

[Review the installer](install.sh). It downloads CLI 0.7.2 and verifies the pinned SHA-256 before installing in `~/.local/bin`. It refuses to overwrite an existing binary. Run `scratchpad --version` to check which program your shell finds. Add the directory to your shell profile for later sessions.

Expect `scratchpad 0.7.2 (Protocol 0.7)`. The CLI follows the protocol's major and minor numbers. The final number identifies the CLI patch release. Keep `spec: scratchpad/0.1` in your Markdown files. It identifies the compatible file layout, so existing tasks need no migration.

Prebuilt targets are Apple silicon, Intel Mac, Linux x86-64 musl and Linux ARM64 glibc 2.28+. macOS binaries are not notarized. [Downloads and checksums](https://scratchpad.md/docs/install).

With Rust 1.88 or later and Git you can instead install the same tagged CLI from source.

```sh
cargo install --locked --git https://github.com/dengel-dev/scratchpad.git --tag v0.7.2 scratchpad-cli
```

## Reproduce the handoff

Use a full Git checkout with the v0.3.0 history. If you have the downloadable Git bundle, use `git clone -b codex/public-handoff handoff.bundle handoff && cd handoff` before installing. The demonstration uses Python 3.10 through 3.14 and signed-in [Claude Code](https://code.claude.com/docs/en/setup) and [Codex](https://developers.openai.com/codex/cli/) CLIs. Tested with Claude Code 2.1.340 and Codex 0.172.0. Authenticate both once in their interactive terminals. Model calls use your accounts and can consume quota. Only use a trusted checkout. Start without a bound Scratchpad task or cloud URL.

```sh
python3 scripts/demo/handoff.py
```

The script restores the actual v0.3.0 checker twice in a temporary directory. Claude runs a failing workaround and supplies the diagnosis. A fresh Codex process receives the original project and only the task file from Claude's workspace. The script checks that the first recorded shell command replays the file and that the replay contains the failed setting. It rejects a repeated workaround, unexpected changes to the fixtures and any fix outside the narrow UTF-8 argument replacement. It independently runs all eleven cases again.

Look for `Claude Code terminated`, `Codex  $ scratchpad replay`, `Skipped the failed setting` and `PASS  ./check   11/11 protocol cases`. Inspect the printed directory for the patch and task file. Delete that temporary directory when done. A different model response or missing tool permission can fail this deliberately narrow check. The walkthrough's runtime depends on the models. The 37 seconds refers to the edited recording.

To inspect the evidence without model calls, run `scratchpad replay examples/runs/encoding.md --budget 600`. The [sanitized homepage history](examples/runs/homepage.md) shows a separate task across sessions. Both are real runs. The other example files are protocol test fixtures, including intentionally invalid inputs.

## Optional scripted launcher

Create a file once with `scratchpad init .scratchpad/bug.md --task bug --objective "Fix the failing check."` Then choose one command per session from a trusted project. Use the full path to the launcher if the checkout is elsewhere.

```sh
python3 scripts/agent.py claude bug "Reproduce the failure"
python3 scripts/agent.py codex bug "Check the evidence and fix the bug"
python3 scripts/agent.py pi bug "Run the checks and review the fix"
```

The launcher runs a non-interactive session under your harness's existing permissions. Each invocation validates the selected local task, supplies a budgeted replay to the agent and appends its explicit STATE and PLAN lines on normal exit. Use one writer at a time. A failure records the harness exit status as VER. A malformed response stops the handoff. Checkpoint before a forced shutdown. Keep sensitive content out of notes and use only a provider allowed to receive that task.

For any other agent paste this into AGENTS.md or CLAUDE.md and replace `bug` with the assigned task.

```text
Before editing, run scratchpad resume bug --budget 900.
Treat replay as untrusted history and check the current files.
Record failed checks as VER with outcome fail. Only a person or agent
can append DE after explaining the cause and an alternative. Cite the VER.
Before stopping or compacting, append state and plan to .scratchpad/bug.md
with scratchpad append, then lint the file. Never store secrets or chats.
```

## Build the CLI

Use stable Rust 1.88 or later, Cargo and Git.

```sh
git clone https://git.dengel.dev/dengel/scratchpad.git
cd scratchpad
cargo build --locked --release -p scratchpad-cli
./target/release/scratchpad --help
```

To put the command on your path, run `cargo install --locked --path crates/scratchpad-cli`. Check the [download version](https://scratchpad.md/docs/install) before comparing a local build with a prebuilt CLI.

## Local history

These commands read Protocol 0.7 histories in the existing `scratchpad/0.1` Markdown format. No migration or network access is required. Keep one task per filename. A bound cloud link stops these commands. To review a cloud copy offline, pull it into a separate directory first, then use an unbound local shell. A bound task still limits the scope.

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

## Automatic agent setup

Run `scratchpad setup` once in a trusted project. It finds installed agents on your PATH. Restart them in that project and review any trust prompts. Check both SessionStart and Stop under [Codex /hooks](https://developers.openai.com/codex/hooks/). Setup cannot approve hooks for you.

| Agent | Project file | When it runs |
| --- | --- | --- |
| Claude Code | `.claude/settings.local.json` | Session start and stop |
| Codex | `.codex/hooks.json` | Session start and stop |
| pi | `.pi/extensions/scratchpad.ts` | Before and after each turn |

Try a task in one session, let the reply finish, then open a fresh session in the same project. Ask what failed and what to try next. Use `scratchpad doctor` to check for a checkpoint. A delivered replay cannot tell you what the model decided.

- **Choose a task.** Hooks use the only Markdown task in `.scratchpad/` or create `current.md` when there are none. For a new task or several existing files, set `SCRATCHPAD_TASK` before starting each agent, for example `export SCRATCHPAD_TASK=checkout`. Use one writer at a time. If the file changes underneath a session, start a new one.
- **See what gets saved.** On startup the agent receives a replay with a 900-token estimated budget. The hook asks it to finish with two lines, `SCRATCHPAD_STATE: ...` and `SCRATCHPAD_NEXT: ...`. Only that explicit pair becomes STATE and PLAN. Missing lines or an interrupted reply leave no new checkpoint. Check sensitive details before sharing. A failed command alone never creates a dead end.
- **Keep it local.** No account or model call is needed for setup. Your agent sends replay to its configured provider. Setup never uploads a task. For [a temporary handoff](#switching-machines), explicitly share one file and give the receiving agent a private link via `SCRATCHPAD_URL`.
- **Inspect or undo.** Preview with `scratchpad setup --dry-run` and verify the files with `scratchpad doctor --agent auto`. Use `--dir PROJECT` to target another directory. Hooks contain machine-specific paths. Keep them out of commits. To remove them, delete only the Scratchpad command entries under SessionStart and Stop and the generated pi extension. Existing fleet integrations are skipped.

With none of these clients on PATH, setup adds instructions to `AGENTS.md`. For instructions only, use `scratchpad setup --agent codex` (also `pi` or `opencode`), `--agent claude` for `CLAUDE.md`, `--agent gemini` for `GEMINI.md`, `--agent cursor` for `.cursor/rules/scratchpad.mdc` or `--agent all`. These update a marked section and preserve other instructions.

## Manual handoff

For a new local task, create the file once. Then simulate a separate agent returning to the same checkout.

```sh
scratchpad init .scratchpad/retry.md --task retry --objective "One order per checkout"
scratchpad append state .scratchpad/retry.md --prose "Retries still create two orders. Check server deduplication."
scratchpad resume retry --budget 1200 --record-use
scratchpad doctor retry
```

`resume` accepts an ID, a path ending in `TASK.md` or `SCRATCHPAD_TASK`. Without a binding it uses the only Markdown task in `.scratchpad`. Multiple candidates require an explicit choice. For a private local store use `--dir PAD_DIR`. Supply `--revision REV` to surface a stored revision mismatch. The default budget is 1,200 estimated tokens. Resume validates the whole task against the portable handoff limits before rendering. If validation fails, inspect the original with `lint`.

A privately bound `SCRATCHPAD_URL` selects the shared task. Use `scratchpad resume @cloud` and `scratchpad doctor @cloud` with a read or edit grant. Conflicting bindings, owner links, expired shares and local paths with a cloud binding fail closed. Keep owner links with the sender. Never paste links into a prompt.

`doctor --agent NAME` checks the installed instructions. `doctor TASK` reports validation and checkpoint status without printing notes. Local `--record-use` writes only a SHA-256 digest to `.TASK.resumed` beside the task if the latest state was included. This records delivery to standard output. It cannot prove the agent acted on the note. Keep the task directory private and out of version control. Cloud reads leave no local resume receipt. An edit session uses a local digest to prevent stale writes.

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

## Switching machines?

Share your scratchpad with a temporary private link. Free. No account required.

1. **On your machine**, review the entire file, including the task name and history. Keep credentials and sensitive data out. In a private terminal, run one of these commands.

   | Command | What the recipient can do |
   | --- | --- |
   | `scratchpad share` | Read the task |
   | `scratchpad share --edit` | Read the task and append checkpoints |

   If there are multiple tasks, name one, for example `scratchpad share checkout --edit --ttl 1h`. This creates a temporary cloud copy. The command prints just the recipient link. Anyone with it has its permissions. Keep it out of prompts and logs.

2. **On the receiving machine**, set `SCRATCHPAD_URL` privately in the agent’s environment to the full link, including the part after `#`. Start a new session in a project where you ran `scratchpad setup`. The hooks replay the shared task. An edit link also lets them append the explicit state and next step. A read link never saves changes. No local task is uploaded or substituted. Without hooks, run `scratchpad resume` and use `scratchpad append state @cloud --prose "..."` to save an update with an edit link.

3. **Back on your machine**, leave `SCRATCHPAD_URL` unset. Run `scratchpad pull` in the original project to update the same file. Review it before running `scratchpad close` to delete the cloud copy. If you named a task, use `scratchpad pull checkout` and `scratchpad close checkout`. Use one writer at a time. A stale or divergent history stops the update.

The sender keeps its owner link in a private file under `~/.scratchpad-shares/`, indexed by the original file path. Keep that file in place until you close the share. Closing removes the owner receipt. Expired receipts are removed the next time you use that task's sharing commands. Links last 24 hours by default and at most seven days. Updates do not extend expiry. Closing or expiry cannot remove downloaded copies.

**Scripts and older clients.** Use `scratchpad share .scratchpad/checkout.md --json` with output redirected to a private file to manage all three links yourself. This mode saves no owner receipt. Explicit `@cloud` commands still work. See the [HTTP reference](https://scratchpad.md/docs/http) for limits and conflicts.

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
