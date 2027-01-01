"""Run after cargo build --workspace. --live uses two temporary synthetic pads."""
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import urllib.request as http
from urllib.error import HTTPError

BIN = Path(__file__).resolve().parents[1] / "target/debug"
LIVE = sys.argv[1:] == ["--live"]
assert LIVE or not sys.argv[1:]


def check(root, origin):
    env = dict(os.environ)
    env.pop("SCRATCHPAD_TEST_ORIGIN", None)
    env.pop("SCRATCHPAD_URL", None)
    env.pop("SCRATCHPAD_TASK", None)
    if not LIVE:
        env["SCRATCHPAD_TEST_ORIGIN"] = origin
    laptop, worker = root / "laptop", root / "worker"
    laptop.mkdir()
    worker.mkdir()
    file = ".scratchpad/handoff_test.md"

    def run(*args, link="", cwd=laptop, ok=True):
        result = subprocess.run([BIN / "scratchpad", *args], cwd=cwd,
                                env=dict(env, SCRATCHPAD_URL=link) if link else env, timeout=35,
                                text=True, capture_output=True)
        assert not link or link.partition("#")[2] not in result.stderr
        assert (result.returncode == 0) == ok, (args[0], result.stderr)
        return result.stdout

    def request(method, link, status, data=None, **headers):
        url, _, key = link.partition("#")
        if key:
            headers["Authorization"] = "Bearer " + key
        try:
            res = http.urlopen(http.Request(url, method=method, data=data,
                                            headers=headers), timeout=15)
        except HTTPError as error:
            res = error
        with res:
            if isinstance(status, tuple):
                assert res.status in status
                return res.status
            assert res.status == status, (method, res.status, status)
            assert "no-store" in res.headers.get("Cache-Control", "")
            return res.headers, res.read()

    run("init", file, "--task", "handoff_test", "--objective", "Synthetic continuity test")
    run("append", "de", file, "--prose", "Prior attempt failed. Use the fixture.")
    initial = (laptop / file).read_bytes()
    run("share", file, "--ttl", "8d", ok=False)
    run("summary", "@cloud", link="https://invalid.example/path#fake-private-fragment", ok=False)
    if not LIVE:
        endpoint = origin + "/v1/pads"
        request("POST", endpoint, 413, b"x" * 262145)
        request("POST", endpoint, 422, initial + b"\napi_key=abcdefghijk\n")
        request("POST", endpoint, 422, initial.replace(b"handoff_test", b"../other"))
        request("POST", endpoint, 400, initial, **{"X-Scratchpad-TTL": "604801"})
        (laptop / "other.md").write_bytes(initial)
        run("share", "other.md", ok=False)

    links = json.loads(run("share", file, "--json", "--ttl", "5m"))
    read, edit, owner = (links[k] for k in ("read", "edit", "owner"))
    base = read.split("#")[0]
    try:
        assert base.endswith("/handoff_test.md") and links["filename"] == "handoff_test.md"
        headers, raw = request("GET", read, 200)
        assert raw == initial
        if not LIVE:
            sealed, = (root / "store").glob("*.pad")
            assert b"Prior attempt" not in sealed.read_bytes()
        request("GET", base, 404)
        request("GET", read.replace("#r.", "#w."), 404)
        request("GET", read.replace("handoff_test.md", "wrong.md"), 404)
        assert b"Prior attempt" not in request("GET", base, 200, Accept="text/html")[1]
        tag = {"If-Match": headers["ETag"]}
        request("PUT", read, 403, raw, **tag)
        request("DELETE", edit, 403)
        request("PUT", edit, 428, raw)
        assert "Prior attempt" in run("resume", link=read, cwd=worker)
        assert "storage: cloud" in run("doctor", link=read, cwd=worker)
        run("resume", "other", link=read, ok=False)
        run("resume", file, link=read, ok=False)
        run("resume", link=owner, ok=False)
        run("resume", "--record-use", link=edit, ok=False)
        assert not list(worker.iterdir())
        assert "Prior attempt" in run("replay", "@cloud", link=read, cwd=worker)
        run("append", "state", "@cloud", "--prose", "Worker checkpoint", link=edit, cwd=worker)
        request("PUT", edit, 412, raw, **tag)
        run("event", "resolved", "@cloud", "--target", "DE-r01-0001",
            "--prose", "Fixture works", link=edit, cwd=worker)
        run("pull", "@cloud", link=read, cwd=worker)
        run("pull", "@cloud", link=read, ok=False)
        run("pull", "@cloud", "--update", link=read)
        assert (worker / file).read_bytes() == (laptop / file).read_bytes()
        run("append", "dec", file, "--prose", "Local follow-up")
        run("push", file, "@cloud", link=edit)
        run("append", "dec", file, "--prose", "Conflicting branch", cwd=worker)
        run("push", file, "@cloud", link=edit, cwd=worker, ok=False)
        run("pull", "@cloud", "--update", link=read, cwd=worker, ok=False)
        assert "Conflicting branch" in (worker / file).read_text()
        assert "Local follow-up" in run("replay", "@cloud", link=read)
        run("lint", "@cloud", link=read)
        run("summary", "@cloud", link=read)
        current, data = request("GET", read, 200)
        assert data == (laptop / file).read_bytes()
        assert current["X-Scratchpad-Expires"] == headers["X-Scratchpad-Expires"]
        request("PUT", edit, 409, raw, **{"If-Match": current["ETag"]})
        # Both writers read the same revision. Only one can commit.
        candidates = []
        for agent in ("first", "second"):
            (root / agent).mkdir()
            (root / agent / "handoff_test.md").write_bytes(data)
            run("append", "state", "handoff_test.md", "--prose", agent, cwd=root / agent)
            candidates.append((root / agent / "handoff_test.md").read_bytes())

        def compete(candidate):
            return request("PUT", edit, (204, 412), candidate, **{"If-Match": current["ETag"]})

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(compete, candidates))
        assert sorted(results) == [204, 412]
        run("pull", "@cloud", "--update", link=read)
        assert (laptop / file).read_bytes() == candidates[results.index(204)]
    finally:
        run("close", "@cloud", link=owner)
    request("GET", read, 404)
    assert "Local follow-up" in run("replay", file)
    print("PASS round trip, roles, expiry preserved, stale and divergent writes, close")
    short = json.loads(run("create", "--cloud", "--task", "short", "--ttl", "3s", "--json"))
    request("GET", short["read"], 200)
    time.sleep(3.2)
    request("GET", short["read"], 404)
    if not LIVE:
        assert not list((root / "store").glob("*.pad"))
    print("PASS automatic expiry")


def shortcuts(root, origin):
    home = root / "home"
    home.mkdir()
    sender, receiver = root / "sender", root / "receiver"
    sender.mkdir()
    receiver.mkdir()
    env = {"HOME": str(home), "PATH": os.environ["PATH"], "SCRATCHPAD_TEST_ORIGIN": origin}

    def cli(*args, link=None, event=None, ok=True, cwd=sender, **extra):
        e = dict(env, **extra)
        if link is not None:
            e["SCRATCHPAD_URL"] = link
        res = subprocess.run([BIN / "scratchpad", *args], env=e, cwd=cwd,
                             input=json.dumps(event) if event else None, capture_output=True,
                             text=True, timeout=15)
        assert origin not in res.stderr and "#o." not in res.stderr
        assert (res.returncode == 0) == ok, (args[0], res.returncode)
        return res.stdout.strip()

    def hook(link, session="test", message=None, ok=True):
        event = {"session_id": session, "hook_event_name": "SessionStart" if message is None else "Stop",
                 "last_assistant_message": message}
        out = cli("hook", "codex", str(receiver.resolve()), link=link, event=event, cwd=receiver, ok=ok)
        assert origin not in out
        return out

    def pads():
        return list((root / "store").glob("*.pad"))

    path = ".scratchpad/demo.md"
    cli("init", path, "--task", "demo", "--objective", "Synthetic access fixture")
    cli("append", "state", path, "--prose", "previous checkpoint")
    cli("setup", "--dry-run")
    cli("resume")
    assert not pads() and not list(home.iterdir())
    cli("share", link="broken", ok=False)
    cli("share", "--edit", "--json", ok=False)
    other = sender / ".scratchpad/other.md"
    other.write_bytes((sender / path).read_bytes())
    cli("share", ok=False)
    assert not pads()
    secret_dir = home / ".scratchpad-shares"
    secret_dir.mkdir(exist_ok=True)
    secret_dir.chmod(0o755)
    cli("share", "demo", ok=False)
    assert not pads()
    secret_dir.chmod(0o700)
    read = cli("share", "demo", "--ttl", "2m")
    assert len(read.splitlines()) == 1 and "#r." in read
    assert len(pads()) == 1
    cli("share", "demo", "--edit", ok=False)
    assert len(pads()) == 1
    other.unlink()
    assert secret_dir.stat().st_mode & 0o077 == 0
    assert all(f.stat().st_mode & 0o077 == 0 for f in secret_dir.iterdir())
    msg = "unrelated text\nSCRATCHPAD_STATE: progress note\nSCRATCHPAD_NEXT: final check"
    ro = hook(read)
    assert "previous checkpoint" in ro and "read-only" in ro and "SCRATCHPAD_NEXT" not in ro
    hook(read, message=msg)
    assert "progress note" not in cli("resume", link=read)
    assert not list(receiver.iterdir())
    cli("close")
    cli("resume", link=read, ok=False)
    assert not pads()

    edit = cli("share", "--edit")
    assert "#w." in edit and len(edit.splitlines()) == 1
    owner = next(f.read_text().splitlines()[1] for f in secret_dir.iterdir() if not f.name.startswith("."))
    hook(owner, ok=False)
    cli("resume", link=edit, SCRATCHPAD_TASK="other", ok=False)
    hook("broken", ok=False)
    assert not list(receiver.iterdir())
    assert "previous checkpoint" in hook(edit, "first")
    hook(edit, "second")
    hook(edit, "first", msg)
    hook(edit, "second", msg, ok=False)
    cli("pull", link="broken", ok=False)
    assert "progress note" not in (sender / path).read_text()
    cli("pull")
    result = (sender / path).read_text()
    assert result.count("progress note") == 1 and "final check" in result
    assert "unrelated text" not in result and "DE-r" not in result
    assert not (receiver / path).exists()
    assert all(origin not in f.read_text() for f in receiver.rglob("*") if f.is_file())
    cli("append", "state", path, "--prose", "local divergence")
    cli("pull", ok=False)
    assert "local divergence" in (sender / path).read_text()
    cli("close", "demo")
    hook(edit, ok=False)
    assert all(f.name in (".lock", ".gitignore") for f in secret_dir.iterdir())
    assert not pads()
    print("PASS opt-in, private owner, scoped replay, edit, stale session, divergence and close")




with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    if LIVE:
        check(root, "https://cloud.scratchpad.md")
    else:
        (root / "store").mkdir()
        server = subprocess.Popen([BIN / "scratchpad-cloud"], text=True, stdout=subprocess.PIPE,
                                  env=dict(os.environ, SCRATCHPAD_DATA=str(root / "store"),
                                           SCRATCHPAD_BIND="127.0.0.1:0"))
        try:
            origin = "http://" + server.stdout.readline().strip().split(" ")[1]
            shortcuts(root, origin)
            check(root, origin)
        finally:
            server.terminate()
            server.wait(timeout=5)
