# Can the voters validate the order directly?

**Yes on these generated histories.** Moving validation to the voters
eliminates two preliminary rounds. Separately, building an unpublished
serving suffix during acceptance reduces the work after the vote. The
[results](../verification.md#voter-side-ordering--2026-12-17) distinguish
a shorter wait for the caller from time to install the same history.
Neither is a sustained rate or a cross-site durability measurement.

## Reproduce

Use a new directory on a sync-honoring local filesystem. The measured
directory occupied about 602 MiB. It includes generated transactions,
the seed, private voter stores and traces. Never use a live authority.
These commands are the same in Nushell and Bash:

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference -p qoredb-goals --bin qoredb-goals
target/release/qoredb-reference vote-order --generated ./vote-order
```

Keep the printed `sha256` separately. Substitute it for `REPORT_SHA256`
and retain the exact reference binary. The verifier reads that file,
`report.json` and `wire-NNN.json`; it does not execute the supplied
binary or reopen the stores. Replay does not repeat the measurements.

```sh
target/release/qoredb-goals verify-vote --bin target/release/qoredb-reference --work ./vote-order --sha256 REPORT_SHA256 --json
cargo test --locked -p qoredb --features quorum --lib quorum::tests::vote
cargo test --locked -p qoredb-reference --test late_order vote_order::
```

The last test kills child processes and removes one member directory
inside each disposable test store. It is separate from the timing run.
See [D044](../architecture.md#d044--validate-the-order-at-the-voters)
for the acceptance, activation and recovery rules.

## Hold the history fixed

Restore the same sealed genesis for each sample. Two of three voters
run in term 2; member 2 is unavailable. Each mode uses Complete commands
and [Carry](closure-014.md). At ACK, both live replicas have applied the
eight target decisions. Their corresponding certificates and serving
state still need installation. Flush both and reopen in term 3.

| Report arm | Separate planner | Build serving state | Target exchanges |
|---|---|---|---:|
| Carry (`Direct`) | Yes | After majority acceptance | 8 |
| Ballot | No | After majority acceptance | 5 |
| DirectDraft | Yes | During acceptance | 8 |
| BallotDraft | No | During acceptance | 5 |

Direct contacts three members for inspection, one for planning, two
for voting and two for learning. Ballot sends the same ordered inputs
to all three and learns on two. The unanswered request still costs
bytes and time. Count four framing bytes per request or reply. The
transport serializes the messages for measurement on the same host;
these are not measured network transfers.

Use twelve repetitions per workload, rotating the four arms and
reversing the order halfway through. Each comparison in `pairs`
reports strict wins across all repetitions and separately for each
execution order. The split need not be even. Match the final chain,
outcomes, feed and per-voter storage charges. A mismatch withholds
the comparison; a timing tie is not a win.

* **Fresh:** eight transactions at cut zero, each writing four
  distinct keys with either 32 or 472 bytes per value.
* **Intervening writer:** use the 472-byte workload. After the initial
  reads, a rival commits key 41 at time 2 and both replicas install it.
  Transaction four, which observed key 41 at effective time 1, now
  reads key 42 at its original cut before finishing its writes.
  The empty `[40,42)` predicate conflicts, the unique insert on 41
  fails, and the read-only transaction commits no writes. The other
  five requests write 9,440 useful bytes.
* **Lagging subscriber:** start with an empty feed. Follow to the
  final cut, consume the first two positions and save the cursor.
  Resume after election and exact retries in groups of four. Count
  pages by positions scanned, not deliveries. In the race, positions
  three and four produce an **empty page with a continuation**. Check
  the full feed at every prefix on both sides of reopen.

The [independent replay](../../crates/goals/src/order_check.rs)
regenerates the inputs, derives outcomes with a scalar key map, rebuilds
the predecessor chain, and checks message envelopes, receipts, ledger
request sizes and phase boundaries. It checks reported frame growth
for consistency across each matched set, not physical block allocation.
Pins bind the evidence bytes, not the truthfulness of the reporter or
its clock. The original [late-order](late-order.md) schedule and
`verify-order` use a separate schema.

## What time is removable?

`order_ns` starts when the target inputs are complete. `ack_ns` and
`drained_ns` start before the rival, if present, and include its
installation and the delayed interaction. Drain includes inspecting
debt and flushing both voters. `cohort_bps_through_drain` divides all
useful target bytes by the sum of these elapsed times; it does not
count the rival's bytes. `reopen_ns` measures clean open and election.
The p95 over twelve observations is their maximum.

For each successful target vote record the local validator interval,
the end of preparation, the ledger commit interval `L` and any private
draft interval `D`. Preparation after validation includes building the
head chain and encoding the vote. The [timing check](../../crates/goals/src/order_check/wire/vote.rs)
requires both `L` and `D` to follow preparation and end inside the
exchange. Neither must contain the other.

For each exchange ending at `e`, compute
`e' = e − (duration(L) − duration(L ∩ D))`. Without a draft the
intersection is zero. For an unanswered request keep `e' = e`.
Subtract **only** `max(e) − max(e')` from the order interval. The
slowest voter can change. Do not add the voters' elapsed times or
subtract work that ran alongside the ledger. Validation, draft
construction, the leader's checks, learning and scheduling still count.
`summed_overlap` measures concurrent work across voters, not saved
wall time. Report medians of per-sample maxima, not sums of medians.

The planning screen is 8 ns per useful byte at 100 MB/s with 20%
reserve. It prices a serial dependency **in this schedule**, not an
ACK deadline. Even a free ledger here does not make installation
free. The experiment never omits a real durable write.
