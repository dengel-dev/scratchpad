"""Use an isolated Pi CLI with an offline loopback model to observe replay on turn one."""

from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import threading

seen = []
expected = b"synthetic-login-fixture"


class Model(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        raw = self.rfile.read(int(self.headers["Content-Length"]))
        seen.append(
            b"SCRATCHPAD_NEXT" in raw
            and expected in raw
            and b"private-previous-prompt" not in raw
            and b"cloud.scratchpad.md/v1/pads/" not in raw
        )
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        delta = {
            "role": "assistant",
            "content": "private-previous-prompt\nSCRATCHPAD_STATE: synthetic-next-fixture\nSCRATCHPAD_NEXT: rerun the test",
        }
        finish = "stop"
        for delta, reason in [(delta, None), ({}, finish)]:
            payload = {
                "id": "smoke",
                "object": "chat.completion.chunk",
                "model": "offline-test",
                "choices": [{"index": 0, "delta": delta, "finish_reason": reason}],
            }
            self.wfile.write(b"data: " + json.dumps(payload).encode() + b"\n\n")
        self.wfile.write(b"data: [DONE]\n\n")


with (
    tempfile.TemporaryDirectory() as work,
    HTTPServer(("127.0.0.1", 0), Model) as server,
):
    threading.Thread(target=server.serve_forever, daemon=True).start()
    home = Path(work)
    agent = home / ".pi/agent"
    agent.mkdir(parents=True)
    repo = home / "project"
    repo.mkdir()
    cli = Path(sys.argv[1]).resolve()
    env = {
        "HOME": work,
        "PATH": os.environ["PATH"],
        "PI_OFFLINE": "1",
        "SCRATCHPAD_TASK": "pilot",
    }

    def pad(*args):
        return sp.check_output([cli, *args], env=env, cwd=repo)

    pad("setup")
    pad(
        "init",
        ".scratchpad/pilot.md",
        "--task",
        "pilot",
        "--objective",
        "Test an offline handoff",
    )
    pad("append", "state", ".scratchpad/pilot.md", "--prose", expected.decode())
    (agent / "models.json").write_text(
        json.dumps(
            {
                "providers": {
                    "local-fixture": {
                        "baseUrl": f"http://127.0.0.1:{server.server_port}/v1",
                        "api": "openai-completions",
                        "apiKey": "fixture",
                        "models": [
                            {
                                "id": "offline-test",
                                "name": "offline-test",
                                "contextWindow": 64000,
                                "maxTokens": 1024,
                            }
                        ],
                    }
                }
            }
        )
    )

    def run_pi():
        seen.clear()
        result = sp.run(
            [
                "pi",
                "--approve",
                "--offline",
                "--agent-dir",
                agent,
                "--provider",
                "local-fixture",
                "--model",
                "offline-test",
                "--no-session",
                "--no-skills",
                "--no-context-files",
                "--no-tools",
                "-p",
                "Resume the synthetic task.",
            ],
            env=env,
            cwd=repo,
            capture_output=True,
            timeout=30,
        )
        assert result.returncode == 0 and seen and all(seen), (result.returncode, seen)

    run_pi()
    file = repo / ".scratchpad/pilot.md"
    assert "private-previous-prompt" not in file.read_text()
    expected = b"synthetic-next-fixture"
    assert expected in file.read_bytes()
    run_pi()
    print("Two offline pi processes replayed and saved successfully")
