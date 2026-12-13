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
    if not LIVE:
        env["SCRATCHPAD_TEST_ORIGIN"] = origin
    laptop, worker = root / "laptop", root / "worker"
    laptop.mkdir()
    worker.mkdir()
    file = ".scratchpad/handoff_test.md"

    def run(*args, link="", cwd=laptop, ok=True):
        result = subprocess.run([BIN / "scratchpad", *args], cwd=cwd,
                                env=dict(env, SCRATCHPAD_URL=link), timeout=35,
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
            check(root, "http://" + server.stdout.readline().strip().split(" ")[1])
        finally:
            server.terminate()
            server.wait(timeout=5)
