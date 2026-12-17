# Which transaction checks depend on the final order?

**Fewer than a full revalidation, but more than a cache hit.** A voter
can check completed transcripts early and update its observations from
the effects it actually applied. It must still adjudicate dependencies
in the final order. In the [matched test](../verification.md#incremental-certification--2026-12-17)
this moved most validation off the final path without removing the
cost of installing a new serving cut. See
[D045](../architecture.md#d045--reuse-observations-not-transaction-decisions).

## Reproduce

Use a new directory on sync-honoring local storage. The recorded run
used about 918 MiB. It retains the seed, generated voter stores,
transcripts and reports. Do not point it at an existing store. These
commands work in Nushell and Bash:

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference -p qoredb-goals --bin qoredb-goals
target/release/qoredb-reference incremental-order --generated ./incremental-order
```

Retain the exact executable and printed `sha256` separately. Substitute
that digest for `REPORT_SHA256`. The checker reads the executable for
identity, `report.json` and the 200 `wire-NNN.json` files. It neither
executes the supplied binary nor repeats the measurements.

```sh
target/release/qoredb-goals verify-incremental --bin target/release/qoredb-reference --work ./incremental-order --sha256 REPORT_SHA256 --json
cargo test --locked -p qoredb --features quorum --lib -- plan::tests::reuse quorum::tests::recheck
cargo test --locked -p qoredb-reference --test late_order vote_order::recheck
```

The last command kills child processes and removes one voter directory
inside each disposable test store. None of the crash tests contribute
to the timing numbers.

## Controls

Restore one sealed genesis per sample. Use the [D044 transport](vote-order.md)
with members 0 and 1 active and member 2 unavailable. All arms build
the serving suffix privately during durable acceptance. Each requires
the same majority application, proof, final flush and election.

| Arm | Before the rival | Validation at final parent | Private application |
|---|---|---|---|
| DirectDraft | None | Separate planner and both voters | Replay each decision |
| BallotDraft | None | Both voters | Replay each decision |
| Full | None | Both voters | Consume each voter's single-use proof |
| Probe | Check all inputs and compute candidate bindings | Reread affected branch keys, decide in order | Same proof |
| Delta | Identical to Probe | Update descriptors from actual intervening writes, decide in order | Same proof |

Use ten repetitions per workload. Rotate the five arms and reverse
halfway so each pair runs five times in each order. Compare only
samples with identical inputs, decisions, chain, prefix feeds, paged
deliveries and per-member storage charges. `pairs` counts strict wins;
a tie is not a win. Do not pool the workloads.

## Four workloads

Each window has eight completed transactions based at cut zero.
An ordinary update writes four different 472-byte values. The rival,
when present, wins key 41 at effective time 2 and is installed on
both voters before the final call. Unlike D044, **all** target reads
and writes have been supplied before the rival.

| `wide` | `intervening` | Input and expected decisions | Useful B |
|---|---|---|---:|
| false | false | Blind fresh writes, eight updates | 15,104 |
| false | true | Empty `[40,42)` predicate, unique insert on 41, read-only on 42, effective-time-1 observation on 41. Conflict, exists, read-only, five updates | 9,440 |
| true | false | Every transaction guards `[40,56)`, first four at Latest and last four at effective time 1. Eight updates | 15,104 |
| true | true | Same 128 guarded observations. The four latest readers conflict; the other four commit | 7,552 |

The wide case has 32 distinct `(branch, key, selector)` observations.
The rival touches two but changes only one. The four later effective
reads do not see its version. An absence can be invalidated even if
no document was present to lock. Tests also exercise an equal-time
correction, tombstones, a changed final order, different branches,
policy invalidation, a missing observation interval and a voter
without a precheck.

## Read the bill

* `precheck_ns` measures real preliminary work including transport.
  `order_ns` runs from final dispatch through ACK. `ack_ns` starts
  **before** any precheck, includes the competing writer and its flush,
  and ends after majority application. `drained_ns` adds inspecting
  debt and installing both suffixes. The rate includes the rival's
  time but excludes its bytes. No caller think time is fabricated.
* A probe is one validator point lookup, not a disk read, byte count
  or all database work. `Batch.work` describes the logical decision;
  different voters can do different physical work. The transport
  records the change in each replica's probe counter under lock and
  captures any local `last_check()` evidence with the same response.
  `vote_path.physical.per_window` counts the planner, both voters
  and any second validation during draft construction separately.
  The early modes resend full inputs; neither gets free transport.
* The [checker](../../crates/goals/src/order_check/wire/vote/incremental.rs)
  derives the expected probes and decision bindings from an independent
  scalar history, including the hypothetical order *without* the
  rival. It checks the precheck messages, vote and application quorums,
  unavailable requests, every feed prefix and resumed page, retries
  and serialized ledger charges. It cannot attest clocks or prove
  physical I/O from a counter.
* Apply [D044's timing rule](vote-order.md#what-time-is-removable)
  to retain the work that overlaps ledger commit. `min_outside_vote_ns`
  is an even more optimistic sensitivity: remove the **whole** vote
  round including validation, draft, commit and replies. Keep ordering
  work before the vote, leader confirmation, learning and exit. Neither
  sensitivity waives a real write, estimates independent site latency
  or establishes capacity under sustained load.
