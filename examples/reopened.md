---
spec: scratchpad/0.1
task_id: checkout
subject: { scheme: vcs, revision: c91d22e0 }
created: "2026-12-13T12:26:50Z"
next_seq: 15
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

### DEC-r01-0011

```yaml
id: DEC-r01-0011
type: DEC
seq: 11
created: "2026-12-13T14:16:29Z"
run_id: r01
author: builder
source: agent
```

Deduplicate by customer and checkout key together.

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

### STATE-r01-0013

```yaml
id: STATE-r01-0013
type: STATE
seq: 13
created: "2026-12-13T14:16:29Z"
run_id: r01
author: builder
source: agent
```

Two customers used the same key. The log shows café and a literal [[/scratchpad:prose]] marker.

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

### PLAN-r01-0014

```yaml
id: PLAN-r01-0014
type: PLAN
seq: 14
created: "2026-12-13T14:16:29Z"
run_id: r01
author: builder
source: agent
```

Expect one order for a retry and two for distinct customers.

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

### EVT-r01-0009

```yaml
id: EVT-r01-0009
type: EVT
seq: 9
created: "2026-12-13T14:16:29Z"
run_id: r01
author: reviewer
source: human
event: reopened
target: DE-r01-0002
```

A mobile client retries directly against the server.

### EVT-r01-0010

```yaml
id: EVT-r01-0010
type: EVT
seq: 10
created: "2026-12-13T14:16:29Z"
run_id: r01
author: reviewer
source: human
event: reviewed
target: DE-r01-0002
review_status: accepted
```

Reproduced with the mobile client.

### EVT-r01-0012

```yaml
id: EVT-r01-0012
type: EVT
seq: 12
created: "2026-12-13T14:16:29Z"
run_id: r01
author: reviewer
source: human
event: superseded
target: DEC-r01-0003
replacement: DEC-r01-0011
```

Different customers can generate the same key.
