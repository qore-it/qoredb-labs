# Can an active range change owners without losing the domain order?

**Yes, in the tested process-loss profile. Keep Batch as the reference.**
Both designs delivered all 32 timed decisions in every cell. The
participant-held design reduced publisher payload but increased the
bytes stored, fetched and moved across the three stores. It did not
eliminate a durability phase.

Unlike the [order reconstruction search](basis-006.md), this test
actually killed and restarted processes during publication and handoff.
It did **not** remove their storage. One machine, a working filesystem,
one exclusive publisher and a trusted directory are still assumptions.
This is not a distributed durability or multi-PB qualification.

[Frozen comparison](handoff-protocol.md) · [engine](../../crates/engine/src/handoff.rs)
· [process driver](../../crates/engine/tests/handoff.rs) · [decision](handoff-007.json)

## Which facts live where?

Each cell uses three fresh QoreDB stores, each opened by its own Linux
process. A owns keys 0–127 and B owns 128–255. P is the single writer
of a separate publication catalog. Local Unix sockets carry requests,
not shared in-memory pointers. All three stores use immediate durability
and allocator snapshots; reopen refuses a full repair.

| Step | Batch | Frontier |
|---|---|---|
| Prepare | Stage values as immutable fragments at their owners. | Add local decision tickets: slot, request ID, guard and ordered key list. Both fragments of a joint decision carry matching tickets. |
| Publish | Atomically record an ordered decision list, object references, commitment, directories and new head at P. | Atomically seal the references, commitment, directories and head at P, without the ordered ticket list. |
| Read and recover | Reassemble committed values in manifest order. | Join tickets by position. Require agreement, full participation and the exact committed order. |

Both paths prepare independent owners concurrently. A successful stage
is **not** permission to serve. Both pay for the slowest preparation
and then one durable catalog commit. Both have versioned key-to-group
and request-to-group directories. Those entries are sorted by directory
key, not published in transaction order. Frontier still knows membership
at P; it is not a decentralized ordering service. Both keep the same
typed intent and group commitment. A single receipt can be recovered
without the client supplying other members of the group.

The experiment supports one trusted domain on one branch. Each group
contains one or two decisions with distinct mutation keys. A conditional
write checks the actual pointer version and two-key empty range, including
changes made earlier in its own group and writes since the pinned read.
The client sees the pointer before selecting the range. This is not
general interactive SQL or a proof of strict serializability.

## What happened on failure

The controller paused P at instrumented boundaries, sent SIGKILL and
checked that no reply escaped. It waited for actual process exit before
starting a successor. P recovered from its catalog and the owners,
not the controller's expected history.

| Interruption or challenge | Required and observed result in all eight cells |
|---|---|
| After both preparations, before closure | Original head, neither effect readable, no feed group for the proposed pair. |
| After durable closure, before ACK | Both decisions returned exactly once at the original positions. Changed intent refused. |
| Rival reads the same empty range | Refused after the winner and again after both winning effects were deleted. Current emptiness was not a valid conflict check. |
| Required B process down | Replay and a dependent write refused, but an independent L-only transaction committed and replayed before B returned. |
| During movement | The initial four L fragments were copied to B and checked. A late L correction arrived in the next pair. Catch-up copied that additional fragment. |
| After the durable fencing record, before activation | P and A were killed. P reopened and activated B without contacting A. A was absent for the last **15 pairs in each cell**. |
| Stale client, returning owner and foreign routing | Old-epoch publication, delayed storage write, mismatched pin and a valid same-length fragment from another group were all refused. |

There were **24 publisher kills and 16 owner kills** in the release
schedule, excluding final cleanup. The three P recoveries decoded
**1, 2 and 2** decisions respectively, each using two catalog lookups
and two fragment fetches. Increasing the preceding R-only history from
0 to 32 groups and inactive registrations from 0 to 8 did not change
those counts. This measures application operations, not underlying
pages read. Idle registrations were persisted rows, not idle servers.

A pinned reader still saw `base` after the move. Recorded latest became
`late`; effective time 20 selected `late`, time 35 selected `base`.
An independent consumer caught up from the seed and stayed live, with
no missing, reordered or split group. It checked 20 groups and 37
decisions per cell, including five untimed decisions. All **296**
delivered decisions matched the expected history. The timing window
closed after the subscriber drained, not at the final write ACK.

### The ninth decision exposed a design problem

The first development implementation refused a move spanning more
than eight decisions. It conflated **how much to copy** with **how much
to replay after a crash**. Instead, a durable cursor now records the
upper cut, next L-bearing group and stopping point. Each call copies
at most eight decisions' worth of complete groups and verifies the
destination before advancing the cursor. Writes may continue between
pages. A separate regression copied nine base decisions and nine more
arriving during the move, across two reopens. Each reopened one
decision. All 18 remained readable with the source unavailable.

This bounds individual calls, not total migration work. A moving range
can still contain most of the domain. Sustained updates can outrun
catch-up, and a page occupies P while it copies. No old fragment or
unreferenced preparation is garbage-collected. The test of an interrupted
fence blocks publication until the missing necessary fence returns.
The old owner may be retired **only after** P durably records both fences.

## Measured release screen

One run per cell on shared Linux/XFS. The offer thread scheduled 16
pairs at 30 ms intervals; every pair touched the same hot R key.
The second offer arrived during the handoff in every cell. The
reference below is not the single-file engine: it is the Batch arm
of the same three-process topology.

| Earlier R groups | Idle | Design | P service/pair ms | ACK p99 ms | Slowest restart ms | Stored frame bytes, all stores |
|---:|---:|---|---:|---:|---:|---:|
| 0 | 0 | Batch | 8.49 | 24.27 | 7.17 | 31,934 |
| 0 | 0 | Frontier | 8.60 | 23.61 | 5.22 | 33,191 |
| 32 | 0 | Frontier | 8.95 | 22.13 | 7.38 | 33,244 |
| 32 | 0 | Batch | 8.61 | 21.40 | 5.04 | 31,940 |
| 0 | 8 | Batch | 8.62 | 23.80 | 6.98 | 31,858 |
| 0 | 8 | Frontier | 8.58 | 24.10 | 5.49 | 33,270 |
| 32 | 8 | Frontier | 9.38 | 22.41 | 7.43 | 33,322 |
| 32 | 8 | Batch | 8.67 | 21.50 | 5.13 | 31,939 |

All eight met the frozen budgets. With 16 samples, nearest-rank p99
is the **maximum**, not a production tail estimate. Latency starts at
the scheduled offer, including waiting through interruption. Maximum
producer lateness was 0.396 ms. Useful throughput was the offered
66.7 decisions/s over 480 ms per cell, **not** measured saturation.
The offer queue peaked at one including service, subscriber lag at
five groups, and oldest ACK-to-verified-delivery age at 88.23 ms.
Drain after the last scheduled offer took 5.63–8.18 ms; end debt was zero.
Subscriber verification is not a media audit of older history.

P service is summed exclusive handler time from starting the base copy
through subscriber drain, including owner waits, hot reads, recovery
and the interrupted switch up to its boundary. It excludes P's outer
IPC framing, process launch, off-CPU time outside handlers and the pause
after the fault marker. The restart metric covers launching a successor
through readiness, plus its initial head request for P. The whole
switch request through P's return took 18.08–20.73 ms, including the
kills. No claimed speedup follows from these single, short samples.

### Where the cost went

Compare matched cells, not the smallest value in each arm:

| Measured quantity during the move and paced workload | Batch | Frontier | Frontier change |
|---|---:|---:|---:|
| P's logical metadata payload | 13,011–13,239 B | 11,677–11,857 B | −9.2 to −11.8% |
| Owner logical payload | 4,034 B | 5,930–5,935 B | +47.0 to +47.1% |
| All logical payload | 17,045–17,273 B | 17,607–17,792 B | +1.9 to +4.1% |
| All stored frame bytes | 31,858–31,940 B | 33,191–33,322 B | +3.9 to +4.4% |
| Verified fragments copied | 754 B | 1,199–1,204 B | +59.0 to +59.7% |
| Fragment bodies fetched | 7,414 B | 11,004–11,024 B | +48.4 to +48.7% |

These are **prototype internal bytes**, not business payload or device
traffic. The first four rows are per-store counter differences. Each
window committed 20 internal transactions at P, two at A and 22 at B.
They include copy, sequence and fence work. Copy bytes are part of the
owner row, not an extra charge. Fetched bodies include the readback for
verification. Frame counts include the engine encoding and compression,
not file allocation, indexes, filesystem writes, energy or network headers.
The [work checker](../../tools/handoff-work.nu) independently reconstructs
the encoding lengths, directory updates and durable payload counts.

Random store identifiers have different decimal JSON lengths. As a
post-run sensitivity, normalizing the domain field to 66 bytes at its
36 occurrences in P and the extra copied Frontier guard still leaves
Frontier **558–561 logical bytes larger**. This is an encoding-specific
result, not a lower bound. Both designs still serialize all closure at P.

**Decision:** keep Batch as a control and stop this ticket-placement
comparison. There is no evidence here that protecting a single
publisher store will suffice, that an idle network is free or that
the catalog can sustain the required growth. [Branches 008](branches-008.md)
subsequently exercised writable forks and ranking on this path. See
the [campaign](../campaign.md) for the current test.

## Reproduce

Use a fresh directory in the project environment. The `handoff` feature
is off by default. The test harness starts only its own local children.

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-handoff.XXXXXX | str trim)
cargo test --locked --offline -p qoredb --features handoff --lib handoff:: -- --test-threads=1
^timeout -k 10s 600s cargo test --release --offline --locked -p qoredb --features handoff --test handoff o> ($w | path join run.log)
nu tools/handoff-evidence.nu ($w | path join run.log) ($w | path join cases.ndjson)
nu tools/handoff-work.nu ($w | path join cases.ndjson) ($w | path join costs.tsv)
```

The [trace verifier](../../tools/handoff-evidence.nu) checks all cells,
outcomes and timings. A correctly reported timing miss remains evidence.
Use `--recorded` only with the archived release log; it checks both
digests in the decision. Fresh runs have different identities and clocks.
