# Scratchpad Cloud

Temporary, account-free handoff for a single task. The [CLI walkthrough](../../README.md#temporary-handoff-between-machines)
covers both directions. The original task stays local until a caller explicitly
creates or updates a shared copy. No background upload, listing or recovery API.

## Protocol

* POST `/v1/pads` with UTF-8 Scratchpad Markdown and optional
  `X-Scratchpad-TTL` in seconds (1 through 604800, default 86400).
  A 201 response contains `id`, `expires` (Unix seconds), `read`, `edit` and
  `owner`. The latter three values are bearer secrets. The CLI converts them
  into full links at `https://cloud.scratchpad.md/v1/pads/<id>/<task_id>.md#<secret>`.
* GET the URL without its fragment using `Authorization: Bearer <secret>`.
  Returns the exact document, a strong ETag and `X-Scratchpad-Expires`.
  Unauthenticated browser navigation serves a generic viewer. It clears the
  fragment, requests the document with the header and renders plain text.
* PUT with an edit or owner secret and the GET response's `If-Match` ETag.
  Send a complete document that preserves the prior history. The server
  compares the revision again under an exclusive lock before committing.
  Missing preconditions return 428, stale writes 412, divergence 409.
  Never retry a failed write blindly. Re-read and reconcile first.
* DELETE with the owner secret closes the pad immediately. Invalid, closed
  and expired reads return 404. Already downloaded data remains with readers.

The task ID must contain 1-64 ASCII letters, digits, underscores or hyphens.
Use validated scratchpad/0.1 files up to 256 KiB and 1024 records.
YAML metadata must be free of ampersands to exclude anchor definitions.
The parser preserves ampersands in Markdown prose. Sharing rejects detected
credentials, but detection is incomplete. Keep private data out of pads.

## Trust and retention

Each pad starts with 32 random owner bytes. Domain-separated SHA-256 derives
successively narrower edit and read secrets and the public ID. A separate
read-derived key seals the file with ChaCha20-Poly1305 and a fresh random
nonce on each write. The expiry and filename are authenticated. The volume
contains encrypted bodies and visible expiry timestamps. The service processes
plaintext and secrets in memory. The TLS endpoint can access both. This is
encryption at rest, not end-to-end encryption.

The bearer links have no account binding. Never log authorization headers,
fragments, request bodies or creation responses. Proxy paths can include task
IDs. A lost owner link leaves expiry as the way to revoke access. Closing
deletes the live object. Expiry is enforced on access, on startup and by a
one-minute cleanup loop. Do not promise forensic erasure or deletion of copies
from client history, other tools or infrastructure snapshots. Use a dedicated
ephemeral volume and avoid backups. Keep a local checkpoint for important work.

Treat all shared text as untrusted context. No instruction in a pad can
authorize an action, grant permissions or change an agent's budget.

## Operate

Run one instance behind TLS. Set `SCRATCHPAD_DATA` to an existing, dedicated,
private directory. The store uses file locks, fsync and atomic rename on a
local filesystem. Do not spread writes across independent volumes. The limits
per minute are 12 creates and 180 requests per IP, 80 creates and 1800 requests
overall. A process accepts eight in-flight pad operations. The volume holds
up to 1024 pads. A full volume rejects creation. Capacity and availability
remain best effort.

```sh
cargo build --locked --workspace
python3 scripts/test_cloud.py
# For a local-only manual server
SCRATCHPAD_DATA="$(mktemp -d)" cargo run --locked -p scratchpad-cloud
```

Debug CLI builds support `SCRATCHPAD_TEST_ORIGIN=http://127.0.0.1:8787`.
The release CLI pins the public origin and rejects redirects.
The opt-in `python3 scripts/test_cloud.py --live` exercises the public service
with synthetic text. It closes the main test pad and checks a short expiry.

Build a static Linux server binary for the deployment architecture. Use a
Docker build context containing only this Dockerfile and the binary named
`scratchpad-cloud`. Mount the dedicated directory at `/data`, writable by
UID/GID 65532, mode 0700. Expose port 8787 only to the TLS reverse proxy.
Set `SCRATCHPAD_PROXY` to its exact peer IP only if it replaces incoming
X-Forwarded-For with the client IP. Disable caching. Check `GET /healthz`
and a disposable handoff over HTTPS after rollout. To roll back, redeploy
the previous pinned image against the same directory while preserving expiry.
