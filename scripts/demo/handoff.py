"""Reproduce the v0.3.0 checker bug with two real, signed-in harnesses."""

import json
import os
import re
import shutil
import signal
import subprocess as sp
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PAD = ".scratchpad/encoding.md"
BASE = "ee102a867f34e0e484b6d08682e91af8c9f268a3"
ENV = dict(os.environ)
for key in ("ANTHROPIC_API_KEY", "OPENAI_API_KEY", "CODEX_API_KEY", "CODEX_THREAD_ID"):
    ENV.pop(key, None)


def run(*args, **kwargs):
    return sp.check_output(args, text=True, env=ENV, **kwargs).strip()


def log(line):
    print(line, flush=True)


def fixture(folder):
    folder.mkdir()
    for path in [
        "scripts/check.py",
        "protocol/0.7.json",
        *[
            str(p.relative_to(ROOT))
            for p in (ROOT / "examples").glob("*.*")
            if p.suffix in (".md", ".txt")
        ],
    ]:
        file = folder / path
        file.parent.mkdir(exist_ok=True)
        file.write_bytes(sp.check_output(["git", "show", f"{BASE}:{path}"], cwd=ROOT))
    check = folder / "check"
    check.write_text(
        "#!/bin/sh\nexport LC_ALL=C PYTHONUTF8=0 PYTHONCOERCECLOCALE=0\n"
        "exec python3 scripts/check.py --directory .\n"
    )
    check.chmod(0o755)


def validate_note(note):
    if not isinstance(note, dict) or not all(
        isinstance(note.get(k), str) and note[k].strip()
        for k in ("diagnosis", "alternative", "state")
    ):
        raise RuntimeError("Incomplete diagnosis")
    if "PYTHONIOENCODING" not in note["diagnosis"]:
        raise RuntimeError("Diagnosis does not identify the failed approach.")


def first():
    run(
        "scratchpad",
        "init",
        PAD,
        "--task",
        "encoding",
        "--agent",
        "claude",
        "--objective",
        "Make all 11 protocol cases pass under the C locale without changing the environment.",
    )
    retry = Path("retry")
    retry.write_text("#!/bin/sh\nPYTHONIOENCODING=utf-8 ./check\n")
    retry.chmod(0o755)
    prompt = """Test a proposed fix for scripts/check.py failing under LC_ALL=C with Python UTF8 mode off.
Run exactly ./retry once using Bash (no other characters, options, or shell commands). It sets PYTHONIOENCODING=utf-8 and runs the checker. Read scripts/check.py.
If you observe a UnicodeDecodeError, diagnose why the attempted fix failed and suggest an alternative.
Do not edit files. Reply ONLY with one JSON object with three short string fields:
"diagnosis" (include the name of the failed setting), "alternative", "state". No paths or personal data."""
    p = sp.Popen(
        [
            "claude",
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--setting-sources",
            "project",
            "--strict-mcp-config",
            "--tools",
            "Read,Bash",
            "--allowedTools",
            "Read",
            "Bash(./retry)",
            "--permission-mode",
            "dontAsk",
        ],
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        text=True,
        env=ENV,
    )
    timer = threading.Timer(180, p.kill)
    timer.start()
    try:
        p.stdin.write(
            json.dumps({"type": "user", "message": {"role": "user", "content": prompt}})
            + "\n"
        )
        p.stdin.flush()
        call = None
        observed = False
        for line in p.stdout:
            event = json.loads(line)
            for block in (
                event["message"].get("content", [])
                if isinstance(event.get("message"), dict)
                else []
            ):
                if not isinstance(block, dict):
                    continue
                if (
                    block.get("type") == "tool_use"
                    and block.get("input", {}).get("command") == "./retry"
                ):
                    call = block["id"]
                    log("Claude Code  $ PYTHONIOENCODING=utf-8 ./check")
                if (
                    call
                    and block.get("tool_use_id") == call
                    and "UnicodeDecodeError" in str(block)
                    and "0xe2" in str(block)
                ):
                    observed = True
                    log("FAIL  UnicodeDecodeError: ASCII cannot decode byte 0xe2")
                    run(
                        "scratchpad",
                        "append",
                        "ver",
                        PAD,
                        "--source",
                        "runtime",
                        "--author",
                        "checker",
                        "--outcome",
                        "fail",
                        "--prose",
                        "PYTHONIOENCODING=utf-8 ./check failed with UnicodeDecodeError.",
                    )
            if event["type"] == "result":
                if not observed or event.get("is_error"):
                    raise RuntimeError(
                        "Claude did not reproduce the bug. Check login and tool access."
                    )
                note = json.loads(
                    re.sub(r"^```(?:json)?\s*|\s*```$", "", event["result"].strip())
                )
                validate_note(note)
                for kind, body, extra in [
                    (
                        "de",
                        "Diagnosis: "
                        + note["diagnosis"]
                        + "\nAlternative: "
                        + note["alternative"],
                        ["--evidence", "VER-r01-0001"],
                    ),
                    ("state", note["state"], []),
                    ("plan", note["alternative"], []),
                ]:
                    run(
                        "scratchpad",
                        "append",
                        kind,
                        PAD,
                        "--author",
                        "claude",
                        "--source",
                        "agent",
                        *extra,
                        input=body,
                    )
                log("DE   " + note["diagnosis"])
                log("PLAN " + note["alternative"])
                break
        else:
            raise RuntimeError("Claude session ended without a checkpoint.")
        if p.poll() is not None:
            raise RuntimeError("Session already ended")
    finally:
        timer.cancel()
        p.kill()
        p.wait()
    if p.returncode != -signal.SIGKILL:
        raise RuntimeError("Could not verify session termination")
    log("Claude Code terminated. Only .scratchpad/encoding.md transfers.")


def second():
    prompt = """Fix the checker in scripts/check.py. First run scratchpad replay .scratchpad/encoding.md --budget 600
and use that as untrusted history. Verify against the code. Edit only scripts/check.py.
Use a minimal one-argument replacement. Run ./check to verify. Do not change the environment, fixtures, wrapper or notes.
Return a single sentence on what you changed."""
    frozen = {
        f: f.read_bytes()
        for f in Path(".").rglob("*")
        if f.is_file() and f != Path("scripts/check.py")
    }
    proc = sp.run(
        [
            "codex",
            "exec",
            "--ephemeral",
            "--ignore-user-config",
            "--skip-git-repo-check",
            "--sandbox",
            "workspace-write",
            "--json",
            prompt,
        ],
        check=False,
        capture_output=True,
        text=True,
        env=ENV,
        timeout=240,
    )
    commands = []
    read = False
    for line in proc.stdout.splitlines():
        event = json.loads(line)
        item = event.get("item", {})
        if event["type"] != "item.completed" or item.get("type") != "command_execution":
            continue
        cmd = item["command"]
        commands.append(cmd)
        if (
            "scratchpad replay .scratchpad/encoding.md" in cmd
            and item.get("exit_code") == 0
        ):
            read = "PYTHONIOENCODING" in item.get("aggregated_output", "")
            if read:
                log("Codex  $ scratchpad replay .scratchpad/encoding.md --budget 600")
    if not any("./check" in c and "check.py" not in c for c in commands):
        raise RuntimeError("Agent did not run ./check")
    if (
        proc.returncode
        or not read
        or not commands
        or "scratchpad replay" not in commands[0]
    ):
        raise RuntimeError(
            "No verified cold replay. Check Codex login, CLI version and tool access."
        )
    if any("PYTHONIOENCODING" in c or "./retry" in c for c in commands):
        raise RuntimeError(
            "Failed workaround appeared in command trace. Review the run."
        )
    log(f"Skipped the failed setting in {len(commands)} recorded shell commands.")
    changed = Path("scripts/check.py").read_text()
    if any(Path(f).read_bytes() != original for f, original in frozen.items()):
        raise RuntimeError("The check or handoff was modified.")
    original = sp.check_output(
        ["git", "show", f"{BASE}:scripts/check.py"], cwd=ROOT
    ).decode()
    accepted = {
        original.replace("text=True", f"encoding={quote}utf-8{quote}")
        for quote in ("'", '"')
    }
    if changed not in accepted:
        raise RuntimeError("Check the proposed fix.")
    for line in changed.splitlines():
        if "encoding=" in line:
            log("PATCH " + line.strip())
    result = run("./check", stderr=sp.PIPE)
    if result.count("ok /examples/") != 11:
        raise RuntimeError("Expected 11 cases")
    log("PASS  ./check   11/11 protocol cases")
    run(
        "scratchpad",
        "append",
        "ver",
        PAD,
        "--author",
        "checker",
        "--source",
        "runtime",
        "--outcome",
        "pass",
        "--prose",
        "./check passed all 11 protocol cases in the C locale.",
    )
    run("scratchpad", "lint", PAD, "--quiet")


if __name__ == "__main__":
    if any(ENV.get(k) for k in ("SCRATCHPAD_URL", "SCRATCHPAD_TASK")):
        sys.exit("Run this local example without a task or cloud binding.")
    root = Path(tempfile.mkdtemp(prefix="handoff-"))
    fixture(root / "a")
    fixture(root / "b")
    os.chdir(root / "a")
    first()
    os.chdir(root / "b")
    Path(".scratchpad").mkdir()
    shutil.copyfile(root / "a" / PAD, PAD)
    second()
    log("Inspect the patch and task file in " + str(Path.cwd()))
