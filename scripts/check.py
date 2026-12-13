"""Check a local Scratchpad CLI against the public examples. Requires Python 3."""
import argparse
import json
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.request import urlopen


def load(path):
    if args.directory:
        return (Path(args.directory) / path.lstrip("/")).read_bytes()
    with urlopen("https://scratchpad.md" + path, timeout=15) as response:
        return response.read(262145)


def check(case):
    text = load(case["file"])
    with tempfile.TemporaryDirectory() as tmp:
        pad = Path(tmp) / "checkout.md"
        pad.write_bytes(text)
        result = subprocess.run([args.cli, "lint", pad], capture_output=True, timeout=10)
        if result.returncode != (0 if case["valid"] else 1):
            raise ValueError("unexpected lint status for " + case["file"])
        if case["valid"]:
            replay = subprocess.check_output(
                [args.cli, "replay", pad, "--budget", str(case["budget"])],
                text=True, timeout=10)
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
    args = parser.parse_args()
    for example in json.loads(load("/protocol/0.2.json"))["cases"]:
        check(example)
