# Handoff 007: freeze before implementation

**Which records need a common durable closure, and can service resume
without consulting the retired process?** Compare two implementations,
not another count of possible encodings. Keep the [contract](../contract.md),
[prior work](architecture-frontier.md), [order counterexample](basis-006.md)
and the eight-decision local recovery limit. Generated, single-host
experiment only. No new product defaults, training or qualification.

## Architecture and prediction

Use three independently killable processes: A owns L, B owns R, and
P owns the fenced publication service. Give each its own durable QoreDB
store with allocator snapshots. Use local IPC, trusted callers and a
single exclusive P; a successor may open its store only after P dies.
No shared in-memory authority, recovery from the test driver or assumed
cross-host fencing. No extra replicas in either arm. Storage survives
SIGKILL. An absent required owner can block; an obsolete owner must not.

- **Batch** stages immutable payload fragments at participating owners.
  One atomic P commit binds their digests to the ordered decision records.
- **Frontier** stages the decision records with affected participants,
  including position and identity for each contribution. P atomically
  closes the group by references and commitments, **not** an ordered
  list of decisions. Require matching complete contributions on replay.
- Both use direct versioned key and retry directories, the same logical
  group and position IDs, verified immutable placements, binding to the
  same publication and exact retry checks. Both can prepare owners
  concurrently, publish one or two decisions together and reuse the
  same durability primitives. Never expose an in-doubt preparation.

For a group touching `p` processes, staged before closure, the modeled
critical durability path is `max(stage[1..p]) + close`, not the sum of
all owner waits. Both pay two dependent durable phases. Frontier can
shrink P's ordered record, but duplicates decisions touching both routes
and still needs a closed prefix. Distinguish central and aggregate bytes.
At period `T` per pair require mean exclusive P work ≤ `0.8T`; a reduction
in P bytes alone is not a win. Compare the same failure and copy work.

## Schedule and oracle

Run both arms on `(cold, idle)` in `{0,32} × {0,8}`. Cold = earlier
R-only committed groups outside the moving range. Idle = additional
persisted inactive ownership registrations, not extra machines. Do
not read their payloads or poll them on handoff. Alternate arm order
across cells. One measured release run per cell, no latency generalization.

1. Seed two routes, pin an old reader and leave a subscriber behind.
   Two clients read an actual pointer on R and choose the second,
   empty range on L after seeing it. Both try to claim it at different
   keys with a second effect on R. Order the contenders explicitly;
   validate the actual pointer, range, generation and intervening writes.
2. Kill P **after** the winning pair's preparations but **before** durable
   closure. Restart and require the prior complete prefix. Redeliver,
   kill after closure before ACK, reopen, retry exactly and reject a
   changed intent. The competitor cannot publish. Delete both effects
   atomically; the old proof must still fail on the now empty range.
   Test a foreign same-length binding and unavailable required data.
3. Start moving L to B. Copy the bounded active L chain, not unrelated
   cold history. Keep the originals. Accept a late effective-time update
   to L during migration and unrelated writes to R. Catch up the delta.
   Persist the handoff, fence old writers at storage and kill P at a
   transition boundary. Prove a restarted old writer rejects its old
   generation. Take A offline; activate or resume from durable evidence
   and serve the moved history without it. Separately restart B.
4. Compare every exposed group, receipt, ordering, old and current
   reads and late selection with a separate deterministic reference
   based on client requests, not the recovery representation. Consume
   the backlog in order through live commits, never split a pair.

Use **16 pairs**, offered every **30 ms** independent of completion.
The first includes the late L correction. Keep a hot R key in every
pair. Include transition and subscriber interference in elapsed time
and queueing; distinguish fault downtime from service. Subscriber
reads verify the projection against the oracle; report peak outstanding
offers, projection lag, oldest outstanding verification age and end
debt. Measure aggregate encoded work, exclusive publisher service,
offer-to-ACK p99, useful transactions/s, copy volume and restart work.
State the scope of every byte and time count, including exclusions.

## Stop rules

Require exact outcomes, 32 new timed decisions, no end debt after
draining, mean P work ≤24 ms per pair, offer-to-ACK p99 ≤150 ms including
the handoff interruption, drain within 2 s of the final offer and
recovery within 2 s per restart. All are synthetic development screens.
A failed timing screen is evidence, not a reason to reroll. Require
bounded direct recovery, no full repair, no more than eight decisions
replayed, and no cold or idle traversal. Expose refusals and timeouts.
Bound individual IPC waits and the entire exercise.

Stop immediately on an inconsistent prefix, half transaction, false
absence, missed conflict, incorrect retry, stale admission or reliance
on a missing former owner after the protected handoff. Keep Batch
unless Frontier preserves these properties and has a credible path to
a strict whole-system improvement after charging the displaced work.
The shared host cannot establish power-loss, media, partition, multi-PB
or production guarantees.
