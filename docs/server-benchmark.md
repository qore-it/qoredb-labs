# Serving benchmark: `bench-server`

`bench-server` measures and validates the `qoredb serve` socket against a
generated history. It runs the supplied executable as a separate process and
replays every reply independently; it never imports the engine. It is local
serving evidence, not multi-PB, durability, product or performance
qualification.

```sh
qoredb-goals bench-server --bin FILE --work FRESH_DIR \
    [--clients N] [--operations N] [--payload-bytes N] \
    [--group-size N] [--against REPORT] [--json]
```

`--bin` must be an explicit path to a trusted local `qoredb` executable.
`--work` must not exist and its parent must exist; every artifact stays under
it. `--clients` is 1..=64 (default 4), `--operations` is 1..=256 per client
(default 25) and `--payload-bytes` is 1..=8192 (default 256). The run refuses
more than 4,096 commits. The binary is hashed before and after the run.
`--group-size` is the same bound for both modes, 1..=8 (default 1).
Compare a run with another width via `--against` on the same inputs.

## Lifecycle

For each of two modes the command prepares a fresh store and a bounded service:

```sh
./qoredb init ROOT
./qoredb serve ROOT --socket PATH --max-clients N [--serial] [--group-size N]
```

`ROOT` must not exist beforehand, so `init` creates it. The socket lives in a
private (`0700`) directory owned by the current user inside `FRESH_DIR`; its
path must be at most 107 bytes. Each serve start uses a fresh socket name, so a
previous socket is never unlinked or reused. The parent directory mode and
owner are checked before the service starts.

`serve` must print exactly one readiness line on stdout:

```text
{"ready":true,"v":1,"store_id":[16 bytes],"socket":"...","serial":false,"max_clients":4,"idle_ms":60000,"group_size":8}
```

Readiness is bounded to 60 s. The reported `store_id` must equal the store's
`init` identity. The two modes are:

- **serial**: `serve --serial`, reads take the same lock as business writes.
- **concurrent**: normal service, snapshot reads run independently of the writer.

Both modes release the same number of warmed client programs together.
Each client issues one request at a time; the order between clients can
differ. The modes measure the same generated inputs, not the same global
interleaving or a fixed open-loop arrival rate.

Both modes submit the same generated inputs: `clients x operations` commits
with one put each, a client-scoped entity `bench/c{client}/e{op}`, request ID
`bench-c{client}-o{op}`, a deterministic payload of exactly `--payload-bytes`,
and `event_time` null. The workload fingerprint binds the seed, sizes, request
IDs, entities and every payload digest, so the two modes are comparable.

Warm-up is one unmeasured `info` per connection after readiness. Measurements
start afterwards, with all connections already open; they do not include
`init`, readiness or connection setup.

Each client interleaves its next commit with pinned reads and one live feed
page, so the reported transactions per second and payload per second describe
that mixed client program, not commit-only throughput. The history is bounded
at 4,096 commits (at most 32 MiB of logical payload). The verifier also
holds ACKs, expected bodies, live-window digests and page buffers.
Feed pages carry at most 64 transactions. Each mode has a 15-minute deadline.

After replay and final-state checks, the runner kills the **original
writer** (`SIGKILL`) without a clean close. It runs `qoredb recover ROOT`,
starts a second service on a fresh socket and verifies the acknowledged
history. It then shuts down normally, reopens on a third socket and
replays the same history again. Both graceful shutdowns must exit
successfully within 15 seconds. Failure paths kill and reap the child.
This is a process crash with surviving files, not power or machine loss.

## Protocol used

Persistent Unix stream. Each request is one 4-byte big-endian unsigned byte
length followed by UTF-8 JSON; each reply is the same framing with
`{"v":1,"result":<JSON>}` (including `null`) or
`{"v":1,"error":{"code":"...","message":"..."}}`. No initial hello. Requests
are limited to 9 MiB and replies to 40 MiB, with a 30 s per-call timeout. The
benchmark calls:

```text
{"op":"info"}
{"op":"commit","request":{"request_id":"...","mutations":[...]}}
{"op":"pin","branch":"main","at":null|SEQUENCE}
{"op":"point","cut":<BranchCut>,"entity":"...","selector":"latest"}
{"op":"feed","cut":<BranchCut>,"after":SEQUENCE,
 "limits":{"rows":64,"bytes":8388608,"examined":256}}
{"op":"shutdown"}
```

Any protocol error, malformed reply, unknown envelope or service error fails
the run and is reported; it is never retried or ignored.

## Validation

The generator is the oracle. Each check records passes and the first failure:

- `init` and `serve.ready`: the store is created and readiness arrives.
- `serve.identity`: readiness, `info`, cuts, receipts and transactions carry
  the same 16-byte store ID; a main cut has `branch` `main` and `branch_id`
  equal to the store ID.
- `warmup`: one `info` per connection.
- `writes.acks`: every receipt reports the store ID, one event and a strictly
  increasing sequence per client.
- `writes.sequence`: acknowledged sequences are unique and contiguous.
  On servers advertising `group_size`, `commit_stats` must account for
  all fresh ACKs without replays, errors or fallback. Verify the number
  of shared positions against the number of shared physical commits,
  client count and observed maximum width. A requested width is not
  evidence of sharing.
- `reads.pinned`: after each acknowledgement, `pin` at the current head yields
  a cut at or after that sequence, and `point` at that cut returns exactly the
  acknowledged version, entity and payload.
- `reads.stale`: `pin` at an earlier sequence returns that exact cut; the
  earlier version and payload are visible there, and the newer write is
  absent. Newer writes never leak into an older pinned cut.
- `feed.live`: a short window ending at a pinned cut contains every position
  in `(after, cut.sequence]` and respects the page budgets. Digests of every
  observed request, entity and payload must match the merged ACK ledger,
  including other clients' transactions.
- `state.sequence`: `info.head` equals the last acknowledged sequence, `events`
  equals the commit count, logical payload equals the generated payload bytes,
  and frames are non-zero.
- `feed.replay`: pages from `after = 0` replay every transaction exactly once,
  in contiguous order, with main origin, main order `(sequence, 0)`, the
  generated request ID, one event with the generated entity, payload, version
  position and no predecessor or prior version. Per-client operation order
  must match the generation order.
- `state.payloads` and `state.absence`: every final latest point equals the
  generated write, and an unwritten entity resolves to `null`.
- `shutdown`: graceful shutdown returns `true` and the process exits
  successfully, twice (after recovery and after clean restart). A process that
  must be killed fails this check.
- `restart.acked_prefix` and `recovery.acked_prefix`: after a graceful
  restart and after `recover` + restart, the logical state is unchanged and the
  full acknowledged history replays identically.
- `recover.command`: `recover` exits successfully, prints `info`, and preserves
  head, events, logical payload and identity.
- `client.thread`, `run.deadline`: a panicked client or a run over 15 minutes
  fails the mode.

A check that never ran is `unchecked`, and the mode fails. `report.status` is
`passed` only when every check in both modes passed.

## Reported measurements

Measurements cover the generated phase only, end to end from request write to
reply read:

- committed transactions per second and useful payload bytes per second
  (acknowledged logical payload / measured wall time);
- p50, p95, p99 and maximum latency for `commit`, `pin`, `point`, `feed` and
  `info`, reported in microseconds (nearest rank);
- readiness seconds, clients, concurrency and commits;
- the store's logical payload bytes, stored frame bytes, on-disk file bytes and
  head;
- recover command seconds and the time from the unclean kill to a serving
  process, plus whether the acknowledged prefix survived.

File bytes include allocation slack and all regular store files; logical payload is
the generated application payload; stored frames omit indexes. Latencies
include the socket round trip only, not `qoredb` startup.

`report.json` is written under `FRESH_DIR` and, with `--json`, printed on
stdout. The human output summarizes both modes. No figure is extended to a
larger history, another workload or another build.

## Comparing modes and builds

`comparison` reports concurrent versus serial for transaction rate, payload
rate, commit p95 and recovery, and whether both modes covered the same
generated history. `--against REPORT` accepts only a
`qoredb-goals/bench-server-report/v1` or `v2` report with the same protocol version,
the same workload fingerprint and both modes present; a corrupt or foreign
report, or a different workload, is rejected before any run starts. The
baseline records the previous report digest. A positive per-mille change
means a higher value: better for throughput, worse for latency. Rates,
sample counts, percentile ordering, inventories and recovered heads
must be consistent. Failed modes are not used for rate comparisons.
Serial runs first; repeat samples to check variability. The comparison
is descriptive and promotes nothing.

Version 2 includes the configured `group_size` and, when available,
each mode's `publication` counters. The control can run older binaries
without the new flag at width 1. A v1 report is interpreted as width 1
without counters, not as measured evidence of any publication count.
For repeated comparisons and explicit regression rules use
[check-performance](performance.md).

## Failure capture

A binary without `init` or `serve`, an unsupported socket, a foreign identity,
a divergent replay or a process that never becomes ready still produces a
failed `report.json` when the work directory could be created. Failures carry
the first observed detail of each failed check and up to 32 run errors. Socket
directories are private and disposable; no other path is removed.

The [local checker](goal-framework.md#local-store-regression-check-store)
uses the same independent transport on a restored branch history. It
tests transactions, streaming and temporal results without adding
those requests to the measured client program.

