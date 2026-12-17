"""Check a local Scratchpad CLI against the public examples. Requires Python 3."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.request import Request, urlopen


def load(path):
    if not re.fullmatch(r"/(?:examples|protocol)/[a-zA-Z0-9._-]+\.(?:md|json|txt)", path):
        raise ValueError("unexpected fixture path")
    if args.directory:
        return (Path(args.directory) / path.lstrip("/")).read_bytes()
    request = Request("https://scratchpad.md" + path, headers={
        "User-Agent": "Scratchpad-Checker/0.7 (+https://scratchpad.md/check.py)",
    })
    with urlopen(request, timeout=15) as response:
        return response.read(262145)


def check(case):
    text = load(case["file"])
    with tempfile.TemporaryDirectory() as tmp:
        pad = Path(tmp) / "checkout.md"
        pad.write_bytes(text)
        result = subprocess.run([args.cli, "lint", pad], capture_output=True, timeout=10)
        if result.returncode != (0 if case["valid"] else 1):
            raise ValueError("unexpected lint status for " + case["file"])
        if pad.read_bytes() != text:
            raise ValueError("lint modified the document")
        if "diagnostic" in case and case["diagnostic"].encode() not in result.stderr + result.stdout:
            raise ValueError("wrong validation failure for " + case["file"])
        if case["valid"]:
            command = [args.cli, "replay", pad, "--budget", str(case["budget"])]
            if "revision" in case:
                command.extend(["--revision", case["revision"]])
            replay = subprocess.check_output(command, encoding="utf-8", timeout=10)
            if ("**Staleness warning.**" in replay) != case.get("stale", False):
                raise ValueError("unexpected revision result for " + case["file"])
            for record, status in case.get("reviewed", {}).items():
                if f"[[scratchpad:prose id={record} (reviewed: {status}) bytes=" not in replay:
                    raise ValueError("missing review for " + record)
            blocks = re.findall(r"^\[\[scratchpad:prose id=([^\n]+?) bytes=(\d+)\]\]\n(.*?)\n"
                                r"\[\[/scratchpad:prose\]\]$", replay, re.M | re.S)
            if (not blocks or blocks[0][0] != "objective" or len(blocks) != 1 + len(case["included"])
                    or replay.count("[[scratchpad:prose") != len(blocks)
                    or replay.count("[[/scratchpad:prose]]") != len(blocks)
                    or any(len(body.encode("utf-8")) != int(size) for _, size, body in blocks)):
                raise ValueError("invalid replay framing for " + case["file"])
            selected = re.findall(r"^\[\[scratchpad:prose id=([A-Z]+-r\d+-\d+)", replay, re.M)
            omitted = re.findall(r"^- `([A-Z]+-r\d+-\d+)`", replay, re.M)
            if selected != case["included"] or omitted != case["omitted"]:
                raise ValueError("unexpected replay for " + case["file"])
            if "rendering" in case and replay != load(case["rendering"]).decode():
                raise ValueError("unexpected reference rendering")
        if pad.read_bytes() != text:
            raise ValueError("a read modified the document")
    print("ok", case["file"], case.get("budget", "invalid input"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", default="scratchpad")
    parser.add_argument("--directory", help="read from local protocol tree instead of HTTPS")
    parser.add_argument("--protocol", choices=["0.2", "0.7"], default="0.7")
    args = parser.parse_args()
    manifest = json.loads(load(f"/protocol/{args.protocol}.json"))
    if (manifest["protocol"] != "handoff/" + args.protocol or manifest["format"] != "scratchpad/0.1"
            or not manifest["cases"]):
        raise ValueError("unexpected protocol manifest")
    for example in manifest["cases"]:
        check(example)
