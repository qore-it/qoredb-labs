# Replacing a lost voter while its surviving pair serves

**Bulk repair no longer required stopping foreground service in this
experiment.** All 12 release cases committed six more transactions
before admitting the replacement. After admission the replacement and
the other surviving voter served the original history and wrote again
without the donor. There was still a **30.173–36.024 ms exclusive
switch**. This is not zero downtime.

The important assumption is a **protected starting copy**. The learner
already held a verified base. Increasing that base from 0 to 16 decisions
did not increase the missing suffix. This says nothing about how fast
an empty machine could reconstruct petabytes or whether repair keeps
up with an independently arriving workload.

[Frozen comparison](live-protocol.md) · [implementation](../../crates/engine/src/quorum/live.rs)
· [driver](../../crates/engine/tests/live.rs) · [verifier](../../tools/live-evidence.nu)
· [decision](live-010.json)

## What changed

[Quorum 009](quorum-009.md) established that a surviving pair could
recover an uncertain write. Its replacement path stopped service while
it copied the donor's entire voting ledger, catalog and serving stores.
Here the old pair continues serving during the transfer. A fourth set
of stores has **no vote, no client endpoint and no read lease**.

1. `quorum::live::bootstrap` gives three Complete voters and the
   nonvoter a common empty domain. Each has its own ledger and serving
   stores. Their volume identities are recorded at initialization.
   Preinstall the cold prefix by verified command replay and charge
   that work separately.
2. At a learned head with no pending vote, two distinct surviving
   members agree on the same configuration, term and prefix. A
   `Window` binds that cut, both ends of the interval, the target
   ledger identity and the missing member. Pinning examines endpoints,
   not all earlier commands. The source may advance or change terms
   while serving an old window; the bound heads must still match.
3. The donor sends one immutable decision per piece. Verify the window,
   source, checksum, exact predecessor, distinct original voters,
   decoded command and resulting head. Persist the complete command,
   certificate and nonvoting cursor together. Install the projection
   before confirming progress. A crash between those operations leaves
   one projection replay. Resuming the same window cannot rewind the
   cursor or switch the target. A new window starts at the closed head.
4. At the [switch](../../crates/engine/src/quorum/live/switch.rs),
   exclusively hold the old pair and learner. Check the applied head
   including policy, original membership, current term and absence
   of an unresolved acceptance. Both survivors persist a fence bound
   to the same successor **before** enabling a new voter. Re-enrol the
   two survivors, then the learner, then elect in generation 2. No
   decision or projection was transferred at this barrier.

The operator must permanently retire the old member first and serialize
the switch. If interrupted, it must reopen each survivor at its durable
generation and finish with the same learner before allowing the new
election. Tests interrupted after each of the four survivor writes,
reopened the stores, refused an incompatible handover and finished the
original one. A lost final response can be checked by opening the
replacement in its new generation. This is a single fixed three-member
transition, not arbitrary concurrent reconfiguration.

## Which bytes need to move?

All arms retain complete authoritative commands, identical branch
semantics and the same ability to reuse local pieces. None copies a
live database file. A [materialized piece](../../crates/engine/src/handoff/branches/image.rs)
is the exact pinned catalog transaction plus its referenced serving
fragments. Installation checks the receipt, request, previous applied
tag, lane digests, fork owner, directory, block links, changed versions
and policy. It stages and reads back the fragments, then installs the
existing indexes rather than constructing postings again. The donor
uses a point lookup for the policy at that slot, not a scan of all
old restrictions. A regression crosses 128 revisions.

| Path | First seven decisions after the base | Subsequent six |
|---|---|---|
| Replay | Regenerate projections from commands, including locally cached commands | Replay |
| Snapshot | Install pinned materialized pieces; transfer only misses | Replay |
| Units | Install local materialized hits, regenerate on misses | Replay |

Cross 0/16 protected cold decisions with no cache or four pre-positioned
pieces (relative positions 1, 3, 5 and 7). The sparse cache contains
both commands and materialized state in **every** arm. Its generation
requires knowing the cut before loss; this is a controlled reuse test,
not a strategy for predicting failures. An empty cache makes Units
identical to Replay. All paths use one source, at most two decisions
per step, a 1 MiB encoded piece limit and the same foreground schedule.

### Results of the single measured release comparison

| Path | Cache | Repair IPC bytes | New index blocks | Installation time, ms | Exclusive switch, ms |
|---|---|---:|---:|---:|---:|
| Replay | Empty | 23,103–23,113 | 14 | 159.217–161.359 | 31.197–33.568 |
| Units | Empty | 23,021–23,242 | 14 | 158.594–162.822 | 34.222–34.876 |
| Snapshot | Empty | 47,837–49,417 | 7 | 165.814–175.456 | 34.683–34.718 |
| Replay | Four | 20,332–20,383 | 14 | 158.729–164.555 | 33.802–33.893 |
| Units | Four | 20,363–20,444 | 11 | 162.406–164.841 | 32.455–34.742 |
| Snapshot | Four | 31,914–32,396 | 7 | 164.248–167.911 | 30.173–36.024 |

Ranges span the two cold sizes, not repeated trials. Repair IPC counts
framed requests and responses, including controls, restart and progress
evidence. Installation sums per-piece time in the learner, including
local cache reads, checks and durable writes. Do not add it to elapsed
time; work overlapped. Encoded identities, counters and timings vary in
length. Small byte differences between logically identical paths are
not algorithmic savings.

- Snapshot used **57–114% more repair IPC** than matched Replay. Four
  cached pieces let Units avoid three block builds: one of the four
  hits was a fork. Relative to Replay the two changes in installation
  time were **+6.112 ms** and **−2.149 ms**. No consistent win.
- The four cache files themselves cost **16,151–17,002 B** before loss.
  Sending fewer bytes during repair did not pay for creating this cache
  for a single recovery. The 16-decision base cost 10,876–10,963 B of
  encoded input and held 58,250–58,509 B of stored frames. The empty
  initialized base held 2,795–2,822 B. These costs do not disappear
  because they occurred before the outage.
- During repair the learner gained 17,040–17,336 B of ledger frames
  and 36,754–38,001 B of serving frames before admission. Registration
  and election added 1,794–1,820 B to its ledger without changing the
  serving frames. Normal voter messages during the exercise accounted
  for a separate 342,985–364,943 B per cell (serialized equivalents,
  including dropped responses). None of these measures is total device
  I/O, provisioned disk space, energy or a network bill.

## What actually kept working?

The harness removed voter 0's entire directory. With only voter 2
reachable a client read failed. The remaining pair accepted a denial,
then an erasure **while the learner was dead**. The harness used
SIGKILL after the second confirmed piece. The reopened learner resumed
at two, not zero, and did not vote. With the copy in progress both
applied responses for a new two-route transaction were dropped.
The client saw uncertainty, not an invented abort. A new election
recovered the decision. The old acceptance was fenced, an identical
retry returned the same receipt and changed intent failed.

The pair restored a privately deleted document and committed two
further transactions. The learner advanced on the initial window
and two finite tails. Outstanding decisions at the eight observations
were **7, 7, 6, 5, 4, 3, 2, 0**. The conservative peak was eight,
counting offers before confirmation. The maximum measured upper bound
on age until a learner confirmation was **179.607 ms**, from loss for
the existing gap or from the foreground offer for later work. That
is not the time until the third vote becomes usable.

| Release observations | During repair | Including post-switch checks |
|---|---:|---:|
| New committed decisions | 72 | 84 |
| Temporal and other point comparisons | 516 | 1,656 |
| Ranked/range pages | 216 | 762 |
| Feed pages, including filtered empty pages | 132 | 324 |
| Branch-visible deliveries checked | 288 | 1,008 |

Every client answer under test was compared with [logical replay](../../crates/engine/tests/branches/oracle.rs)
or an explicit refusal/identity expectation. Old subscriptions retained
their position but refreshed authorization. The learner never used the
oracle as a repair source. After switching, donor 1 was unavailable.
The replacement and voter 2 refused delayed generation-1 accepts,
reproduced the joint receipt, served old forks under current policy,
and advanced to `cold + 14`.

Five foreground operations per cell overlapped a copy RPC; the sixth
ran while the learner was dead. **45 of 60** overlapping client
responses arrived before that RPC finished, including recovered
retries. This is evidence of overlap, not a sustained arrival-rate
test. The largest timed successful commit call was **28.623 ms**;
for the unanswered operation this metric clocks the successful retry,
not the election. Loss through new election took **272.103–295.407 ms**,
including setup of the learner process, work, interruptions, final
reopen and the switch. The switch timer starts after the learner
reopens and includes exclusive registration, donor removal, election
and delayed-message checks.

## Why stop here?

The [collaborative state transfer paper](https://www.usenix.org/system/files/conference/atc13/atc13-bessani.pdf)
and [bandwidth-adapted transfer](https://arxiv.org/abs/2204.08656)
motivate accounting for donor occupation and piece assignment, not
crediting more bandwidth to a representation. [Fugue](https://www.vldb.org/pvldb/vol19/p3288-zhang.pdf)
uses background snapshot transfer and live deltas in stream processing.
It informs the snapshot control, not database transaction semantics.
[Gauss](https://arxiv.org/html/2602.09441v2) separates preparation
and handover. A ready prefix here likewise does not grant authority.
No result or safety proof from those systems is assumed.

**Keep Replay as the control; change the capacity question.** The
reservation check refuses declared update demand at or above either
byte or installation capacity. It does not measure or enforce those
rates over time. The experiment paced new work by repair steps. The
[campaign](../campaign.md) now requires independently offered work
and accounts for how the base stays protected as history grows.

This was generated data, separate directories on one local XFS volume,
a learner process, and in-process peers with serialized message
accounting. Trusted participants, exclusive administration, no silent
rollback of confirmed storage, logical redaction rather than physical
purge. No multi-host, independent device, arbitrary partition, second
simultaneous failure, continuous availability or multi-PB claim.

## Reproduce

From the project environment, with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-live.XXXXXX | str trim)
cargo test --offline --locked -p qoredb --features quorum --lib -- --test-threads=1 quorum::live:: handoff::branches::image::
^timeout -k 10s 1200s cargo test --offline --locked --release -p qoredb --features quorum --test live o> ($w | path join run.log)
nu tools/live-evidence.nu ($w | path join run.log) ($w | path join checked)
```

Use `--recorded` only with the archived release trace. The extractor
rehashes the domain and command chain from serialized inputs, checks
transitions, work counters, frame lengths, receipts, answer counts,
debt and gate arithmetic. It cannot establish that the host is
authentic or replace the in-process answer checks.
