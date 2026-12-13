---
spec: scratchpad/0.1
task_id: checkout
created: "2026-12-13T12:26:50Z"
next_seq: 9
runs:
  - { id: r01, agent: builder, started: "2026-12-13T12:26:50Z" }
---

## Objective

One order per checkout, even after a retry.

## Decisions

### DEC-r01-0003

```yaml
id: DEC-r01-0003
type: DEC
seq: 3
created: "2026-12-13T12:26:50Z"
run_id: r01
author: builder
source: agent
decision_refs: [DE-r01-0002]
```

Reuse one idempotency key per checkout.

## Dead Ends

### DE-r01-0002

```yaml
id: DE-r01-0002
type: DE
seq: 2
created: "2026-12-13T12:26:50Z"
run_id: r01
author: builder
source: agent
evidence: [VER-r01-0001]
```

Disabling the button missed network retries. Deduplicate on the server.

## Current State

### STATE-r01-0004

```yaml
id: STATE-r01-0004
type: STATE
seq: 4
created: "2026-12-13T12:26:50Z"
run_id: r01
author: builder
source: agent
```

The client sends a stable key. The server still creates duplicates.

### STATE-r01-0007

```yaml
id: STATE-r01-0007
type: STATE
seq: 7
created: "2026-12-13T12:30:04Z"
run_id: r01
author: reviewer
source: agent
```

Gateway now deduplicates checkout retries.

## Verification

### VER-r01-0001

```yaml
id: VER-r01-0001
type: VER
seq: 1
created: "2026-12-13T12:26:50Z"
run_id: r01
author: test
source: runtime
outcome: fail
```

Retry test created two orders.

## Next Steps

### PLAN-r01-0005

```yaml
id: PLAN-r01-0005
type: PLAN
seq: 5
created: "2026-12-13T12:26:50Z"
run_id: r01
author: builder
source: agent
decision_refs: [DEC-r01-0003]
```

Send two concurrent requests with the same key. Assert one order ID.

### PLAN-r01-0008

```yaml
id: PLAN-r01-0008
type: PLAN
seq: 8
created: "2026-12-13T12:30:04Z"
run_id: r01
author: reviewer
source: agent
```

Test two different keys and expect two orders.

## Events

### EVT-r01-0006

```yaml
id: EVT-r01-0006
type: EVT
seq: 6
created: "2026-12-13T12:30:04Z"
run_id: r01
author: reviewer
source: human
event: resolved
target: DE-r01-0002
```

Retries now handled upstream. This UI task covers clicks only.
