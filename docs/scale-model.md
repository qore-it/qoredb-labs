# Scaling an indefinite whole-domain history

**Design for multiple PB and continued growth.** Use decimal retained logical
payload, not input or file length. The [joint floor](baseline-multipb.md) is
2 PB in one domain. The 10 PB column below is a sensitivity point, not an
upper bound or a second product goal. No representative export or multi-PB
topology has been qualified.

## Keep the event source

The product objective is **no capacity-driven change of event source**
for the application. Keep one logical identity, transaction order,
branch ancestry and replay contract as capacity is added and the
underlying media, topology, encoding and software change. A subscriber
must not have to start again at zero. An old retry must not become a
new transaction. Old versions, pins and permitted historical answers
must remain usable under current access and erasure policy.

Every installation is finite. Plan expansion **before** reserve is
exhausted. Add and verify capacity, transfer bounded units while
serving, atomically change the selected placement, then retire old
copies only after safe withdrawal. If space or coverage runs out,
apply backpressure or refuse before ACK. Never evict promised facts,
weaken a vote or return a false absence to keep writing.

For each architecture give a growth rule, not just a table at today's
sizes. As history increases, state:

* what is global, per machine, per active key and per retained unit;
  how new capacity shares the work, including cold-start and repair;
* how offsets, counts, identities, topology and format limits roll
  over without wrapping or renumbering old references;
* the added cost per expansion and the peak coexistence of old
  and new owners, indexes and media, including incomplete transfers;
* which paths require a whole-history walk, rewrite or service stop.
  Background coverage may scale with history, but ordinary expansion
  must not require an offline export and reimport or an authority reset.

Test repeated transitions and the first failing neighbour, keep old
pins and lagging consumers alive, and interrupt the transitions. Report
the largest tested scale and actual limits. Neither a finite stress
test nor a variable-width identifier proves unlimited operation.

**Current implementation is not there.** The ordinary [store and cut
types](../crates/engine/src/types.rs) have `u64` sequence, event and
byte counters; [commit](../crates/engine/src/commit.rs) uses checked
accounting. A wider counter merely postpones exhaustion. Some current
[placement choices](operator.md) must be made before first transfer
and are not live migrations. Do not promise older clients a new wire
range. A successor design needs a compatible, tested transition for
identifiers, cursors, manifests and accounting as well as new media.
The provisional 3 TB installation and a per-call backup safety budget
are separate from these representation limits.

## Storage profiles

Use these combinations for new architecture and cost comparisons:

| Environment | Storage |
|---|---|
| AWS | NVMe + EBS + S3 |
| Local | NVMe + SSD + RustFS |

Keep retained history online. Do not depend on HDDs, physical tape
or a slow restore-only tier. In earlier studies, “tape” means the
[ordered log of decision outcomes](research/bobbin.md), not a choice
of medium. The [earlier HDD cost example](research/capacity-economics.md)
is a historical comparison, not a deployment target.

For each profile, specify where writes become durable before ACK,
where indexes and retained events live, and how reads and repair work
during migration. Price each tier's actual reads, writes, requests
and transfers separately. The targets do not establish performance,
durability or independent failure domains.

## What grows

| Quantity | First-order model | What could break it |
|---|---|---|
| Stored bytes | compressed frames + version/index/receipt metadata × event or transaction count + allocation slack | tiny values, hot/late histories, retained branches, fragmentation or schema/index changes |
| Provisioned bytes | sum of live units, retained backup/replicas, restore workspace, and the maintenance peak | copy placement, migration overlap and branch pins; not just the primary file |
| Import time | transferred input / sustained input bandwidth, and transactions / durable commits per second; the limiting resource wins | ACK tails, cache transitions, background work and skew; shared metadata can stop scale-out |
| Readiness after failure | fixed work + bytes that must be scanned / effective repair bandwidth | global rebuild, broad index repair, loss of a catalog or replica; healthy open is not verified recovery |

## What the floor rules out

| Planning assumption | 2 PB | 10 PB |
|---|---:|---:|
| One complete pass at 1 GB/s | 23.15 days | 115.74 days |
| One complete pass at 10 GB/s | 55.56 hours | 277.78 hours |
| Minimum read rate for one pass in 30 days | 0.772 GB/s | 3.858 GB/s |
| 1,000 logical bytes per version | 2 trillion versions | 10 trillion versions |
| One extra 64-byte record per such version | 128 TB | 640 TB |
| 450 GB logical units, rounded up | 4,445 units | 22,223 units |

Compute pass time as `bytes / sustained_bytes_per_second`, and metadata
as `bytes × descriptor_bytes / mean_payload_bytes`. At a 100-byte mean,
that same descriptor consumes 1.28 PB at the floor. Count **every** index,
ordered decision, proof, retry entry, branch pin, copy and temporary generation.
Read, transfer, write and verification can each require a pass. A repair
window bounds *physical* bytes, not the logical sizing example above.

At a net 100 MB/s the domain adds **3.1536 PB per 365-day year**. With
initial history `H`, net growth `g` and fixed audit bandwidth `a`, a full
pass over a pinned cut at age `t` needs at least `(H + g × t) / a`.
Keeping verification age bounded needs growing capacity or independently
scheduled checks with explicit coverage, not an ever longer queue. Track
both untouched old units and new work; a current tail cannot certify cold
bytes. A finite run can challenge rollover and repair, not prove eternity.

Two design constraints follow before timing anything. First, ordinary
readiness cannot require scanning or coordinating every retained unit.
Second, keeping payload off an ordering path does not remove its metadata
cost. At one million decisions/s a 64-byte decision alone is 64 MB/s and
**2.018 PB/year** before copies. For a batch of `b` decisions costing `F`
fixed bytes plus `d` bytes each, the rate is `decisions/s × (d + F/b)`.
Batching cannot amortize `d`. Charge conflict, dependency and replay work
wherever it moves. These are scenarios, not owner rates or limits.

**Index growth is not just a space multiple.** [Daily partitions](research/run-labels.md)
can require increasing address information per member even with
constant-size outcomes. [Key partitions](research/keyspace.md)
instead split locally, but arbitrary arrival order can force one
different page per cold insertion. A budget for densely written
128-byte receipts does not automatically pay for changing scattered
512-byte sectors. Report the largest independently updated unit,
how often it is touched, what is still held hot and what a full
replacement competes with. More provision per PB at a later stress
point cannot pay an earlier shortfall.

**Separate first placement, lifetime renewal and replacement.**
[Batching](research/shoal.md) may avoid some immediate writes.
The [age bound](research/youngest.md) shows why a single-probe
directory with finite routing state may still need to place some
names again. Charge those repeated index bytes without counting
them as additional application history. Do not put the entire
lifetime obligation in one week's repair bill.

## First single-node release drill

The [release track](production-releases.md) uses a separate 3 TB
planning target. The generated 32× extension to the ladder **also**
ran backup, full verification, restore and a paired committed-feed
audit. It retained 1,027,276,800 logical bytes. It is a process
control, not a new holdout or evidence at terabyte scale. The earlier
16× prediction and holdout below are unchanged.

To reproduce the generated portion on disposable storage, run these
commands from the repository root (identical in Nushell and Bash).
Use a fresh path and allow space for the export, store and verification.
The second command needs `rust-script` on PATH.

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb --bin qoredb-import-plan
nu tools/generated-scale-probe.nu --work /tmp/opencode/release-32 --scale 32
```

Then use `/tmp/opencode/release-32/store` as `TRIAL` in the
[offline drill](production-releases.md#3-check-the-packet-and-rehearse-recovery).
Use the candidate binary throughout. No generated run can substitute
for a representative production source.

## Bounded size ladder

Use the same generated prefix distribution at 1×, 4× and 16×, roughly 32 MB,
128 MB and 514 MB of logical payload. The initial import/restore packet must
pass its sizing rule first. Keep the same immediate durability, 1 MiB creation
cache, Scan recovery, placement and interrupt point (220 transactions).
Bound each cell to 300 s. Use one fresh store per size; require exact matched
generated and committed counts, no replay in resume, every source chunk's
ordered feed intent digest matching, and a complete paged audit. Stream by
chunk; don't extend the 64 MiB full-inventory rehearsal. This ladder does not
repeat backup/restore or measure tail latency.

Fit one affine relationship in retained bytes to each of allocated store
bytes and the sum of the CLI import receipts' `elapsed_ms`, using 1× and 4×
only. This excludes the outer launcher and verification. Freeze the 16×
predictions before running 16×. Grade the predictions against that cell:
at most 10% absolute relative error for allocated bytes and 25% for import
wall time. If a fit misses, don't treat that component as a stable slope.
Even if both pass, use them as conditional inputs, not as confidence intervals
or proof that a single volume scales by another six orders of magnitude.

## Observed holdout

All three cells matched the generated source and paged audit totals on shared
XFS. The largest checked 48 chunks, 9,216 transactions and 9,888 events in
62 audit pages. The imports used the same ACK and recovery behavior.

| Generated scale | Retained logical bytes | Allocated store bytes | Start + resume |
|---|---:|---:|---:|
| 1× fit | 32,102,400 | 31,862,784 | 4.303 s |
| 4× fit | 128,409,600 | 128,016,384 | 16.685 s |
| 16× prediction | 513,638,400 | 512,630,784 | 66.213 s |
| 16× observed | 513,638,400 | 511,201,280 | 64.373 s |

The frozen predictions missed by **0.28% for allocated bytes** and **2.86%
for import time**, both inside the declared bounds. The initial 1× import
completed but the new verifier read a nonexistent envelope field. Its
verification was corrected and resumed against the same store and import
receipts; the 1× import was not repeated.

**Use these as scenarios.** At 16× the allocated primary was 1.00× logical
payload and the apparent file was 1.05×. If that mix held and a backup and
restore both occupied their full file lengths, the three copies alone would
need about **6.2 PB at 2 PB logical**, or **31 PB at 10 PB logical**, before
other replicas, migration or maintenance. At the measured single-stream
7.98 MB/s, importing 2 PB would take about **7.95 years**; replicating that
rate across units is not established. These are useful for provisioning
and throughput targets, not for counting a PB test that did not happen.

To reproduce, build release `qoredb` and `qoredb-import-plan` and run from
the repository root in disposable scratch:

```sh
run=$(mktemp -d /tmp/opencode/qoredb-size-ladder.XXXXXX)
timeout --kill-after=5s 300s nu tools/generated-scale-probe.nu --work "$run/s1" --scale 1
timeout --kill-after=5s 300s nu tools/generated-scale-probe.nu --work "$run/s4" --scale 4
# For each fitted quantity, record 5*y4 - 4*y1 before running the next command.
timeout --kill-after=5s 300s nu tools/generated-scale-probe.nu --work "$run/s16" --scale 16
```

## The design that keeps the contracts stable

- Keep the [one-file engine](architecture.md#d001--start-with-a-disk-indexed-local-candidate)
  as a correctness and performance reference. The PB candidate should use
  independently sealable, movable and verifiable immutable history units,
  with a bounded writable/recovery tail. Choose unit size from measured
  recovery, placement and copy budgets; do not equate a segment with a host.
  For example, a 15-minute scan budget at 500 MB/s allows 450 GB of physical
  scan work, not a domain-wide blocking history walk. Neither number is an owner SLO.
- Separate logical transaction/version/cut identities from physical addresses.
  A catalog switch must preserve pinned readers, branch references and feed
  resume positions across relocation and reclamation. Missing coverage must
  refuse, never report absence.
- A transaction crossing units needs one recoverable decision: all payloads,
  dependency closure and the retry result must survive before an ACK. Don't
  split atomic batches, hide order behind a per-shard cursor, or replace
  strict-current reads with an older consistent snapshot. Payload segmentation
  alone does not distribute commit, predicate or index work.
- The smallest useful topology proof uses **two units**, not huge bytes.
  Cross their boundary with a multi-entity transaction; inject failure before
  and after publication; retry with the same ID; and check point/range, feed
  and pinned snapshot equivalence through sealing or relocation. Compare with
  the single-file reference. Bound the work to reopen or route to a single
  partition as cold metadata fan-out increases. Separately test configured
  multi-host failure classes before claiming resilience.

The [local two-unit proof](two-unit-proof.md#observed-result) passed over
distinct payload fragments and one catalog. The later
[catalog contrast](catalog-recovery.md#observed-work) held the tail fixed
and observed that full catalog repair grew with cold metadata. It rules out
using the fast open alone as a recovery bound. The opt-in
[checkpoint proof](checkpoint-replay.md#observed-fallback) avoided that
walk in release after losing the newest generation. The
[write-side contrast](checkpoint-write-pressure.md#observed-result)
preserved that fallback but missed the journal and latency screens.
The [smaller record](redo-compaction.md#timed-result) cleared the journal
screen without clearing latency. Sharing the root and journal barriers
improved service, but the [write-path pivot](write-path-pivot.md) found
that plausible local gains could not close the queue. The
[fused commit proof](fused-publication.md#observed-result) cleared the
paced work gate on two routes with one sync per publication. It still
materializes a whole catalog per checkpoint and retains a bounded
prototype lane. The [indexed checkpoint proof](indexed-checkpoints.md#observed-result)
bounded changed-page construction and preserved fallback, but missed
the foreground time envelope. These proofs are controls for the
[whole-domain architecture comparison](domain-history.md), not a reason
to invest further in this writer before choosing an authority model.

**Scaling test rule:** model, test the first assumption whose failure would
change the design, then stop or pick one new assumption. Do not spend a larger
storage run trying to prove an unbuilt topology or to repeat a correctness
property already checked by a small exact test.
