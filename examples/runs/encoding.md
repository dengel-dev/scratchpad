---
spec: scratchpad/0.1
task_id: encoding
created: "2026-12-17T06:22:26Z"
next_seq: 6
runs:
  - { id: r01, agent: claude, started: "2026-12-17T06:22:26Z" }
---

## Objective

Make all 11 protocol cases pass under the C locale without changing the environment.

## Decisions

## Dead Ends

### DE-r01-0002

```yaml
id: DE-r01-0002
type: DE
seq: 2
created: "2026-12-17T06:22:33Z"
run_id: r01
author: claude
source: agent
evidence: [VER-r01-0001]
```

Diagnosis: The fix didn't work. PYTHONIOENCODING only changes the encoding of Python's own stdin, stdout and stderr. It doesn't affect subprocess text=True pipes. Those use the locale encoding, which is ASCII under LC_ALL=C, so check_output fails on byte 0xe2 in the replay output.
Alternative: Pass encoding='utf-8' to subprocess.check_output instead of text=True, or decode the bytes with .decode('utf-8'). Another option is to turn on UTF-8 mode with PYTHONUTF8=1 or python -X utf8.

## Current State

### STATE-r01-0003

```yaml
id: STATE-r01-0003
type: STATE
seq: 3
created: "2026-12-17T06:22:33Z"
run_id: r01
author: claude
source: agent
```

Ran ./retry once and got a UnicodeDecodeError ('ascii' codec, byte 0xe2) in check_output. No files were edited and the fix was not re-tested.

## Verification

### VER-r01-0001

```yaml
id: VER-r01-0001
type: VER
seq: 1
created: "2026-12-17T06:22:30Z"
run_id: r01
author: checker
source: runtime
outcome: fail
```

PYTHONIOENCODING=utf-8 ./check failed with UnicodeDecodeError.

### VER-r01-0005

```yaml
id: VER-r01-0005
type: VER
seq: 5
created: "2026-12-17T06:22:54Z"
run_id: r01
author: checker
source: runtime
outcome: pass
```

./check passed all 11 protocol cases in the C locale.

## Next Steps

### PLAN-r01-0004

```yaml
id: PLAN-r01-0004
type: PLAN
seq: 4
created: "2026-12-17T06:22:33Z"
run_id: r01
author: claude
source: agent
```

Pass encoding='utf-8' to subprocess.check_output instead of text=True, or decode the bytes with .decode('utf-8'). Another option is to turn on UTF-8 mode with PYTHONUTF8=1 or python -X utf8.

## Events
