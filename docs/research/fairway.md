# Fairway: charging for the latest reply throughout a backup change

**Recovery worked in all six trials. The writer did not reliably
keep up.** One of two paced runs met both deadlines. Its caller
queue still peaked at 22 against the limit of eight. Even with
the bulk transfer deferred, 906 and 841 of 4,096 replies missed
the deadline. Stop tuning copy speed as the only remedy.

[Plan](fairway-protocol.md) · [Replay and pins](fairway-replay.md)
· [Finding](../findings/fairway.json)

## What changed

[Sluice](sluice.md) issued requests for 8.192 s, leaving most
of each paced copy uncontested. It retained the expected final
position before deleting the source, not before each reply.
[Quay](quay.md) showed why a complete pair of slots is not a
selection. Fairway runs eight times as many requests, keeps the
same 16 ms interval and requires a separately synced selection
on every reply. It also changes the protected generation once.

There is one writer and one pre-service backup. Each arm starts
from a fresh restore of that package. It has a private pair of
nine-slot files, a worker applying changed rows and an independent
path for the latest selection. Those paths share a host and a
filesystem. They do **not** establish independent failure domains.
There is no live enrollment, text index, active service or customer
data in this experiment.

1. The [publisher](../../crates/engine/src/backup/stillwater/mooring/capstan/pace.rs)
   keeps every original due time. Eight protected but unapplied
   records stop further admission until an earlier fold completes.
   Waiting counts against service. For each ordinary operation,
   capture the changed rows, persist the body and witness in
   parallel and read both back. Then write a fresh selection,
   sync, rename, sync its directory and check the selected bytes.
   Only now can the caller receive success.
2. The worker seals its first index at position 2,048, creates a
   second with that exact predecessor and keeps applying later
   records. The predecessor remains bound in metadata after
   all nearby ring entries are reused. A separate worker copies,
   syncs and checks the closed first index. The maximum layer
   length is 256 MiB, distinct from the 256 KiB change-record cap.
3. The [transfer](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway.rs)
   uses ordinary checked restore on the earlier backup, never on
   the live file. After sync, checksum, read-only inspection and
   publication, it writes the matching package manifest. The
   transfer clock includes that step. The first eligible selection
   after **both** workers finish includes the sealed index length,
   SHA-256 and predecessor as well as the exact latest position.
   A late or deferred transfer needs a separately charged switch
   if no foreground publication remains.
4. The new logical base is the replacement package **plus** the
   closed index. It is not a new single-file backup at the later
   cut. The slots and mutable suffix remain shared. After removing
   the generated primary and original first index, [recovery](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/recovery.rs)
   verifies a private working copy of the seal, restores from the
   replacement, checks the suffix origin and replays the two
   outstanding records. It installs the two indexes in order and
   compares the feed, exact decisions and retries, checkpoint and
   pending token. The common original package is kept for the
   other arms, not read by this recovery path.

Small tests checked both readiness orders, failure after publishing
the pair but before changing selection, refusal of a damaged layer
or mismatched predecessor, and loss of an unselected receiver
after the split. [Lockgate](lockgate.md) separately interrupts a
switch between two **complete** packages with a pinned reader.
Its exits and leases are not part of Fairway's timed path.

## All six trials, in order

We loaded one generated main history of **100,000,000,000 logical
payload bytes**: 25,000 transactions and 100,000 events. Three of
the four 1 MB fields per transaction are repetitive. The frames
occupied 25,482,557,941 B; the common backup payload was
26,844,598,272 B. Neither size is a raw import or a capacity ratio.

Counts are cumulative at **65.536 s**, including the original
due times of callers still waiting to issue. The last two records
are deliberately unapplied, so 4,094 is the target for the worker.
All arms eventually answered every offer. A missed reply in these
tables means a late reply, not lost data.

| Arm | Copy | Issued | Replied | Applied | Max callers / archive debt | Scheduled / issued p99 (ms) |
|---|---|---:|---:|---:|---:|---:|
| 0 | Deferred | 3,191 | 3,190 | 3,189 | 907 / 3 | 19,149 / 31.6 |
| 1 | Full | 2,529 | 2,528 | 2,527 | 1,569 / 3 | 33,911 / 187.4 |
| 2 | Paced | 2,535 | 2,534 | 2,534 | 1,562 / 3 | 31,772 / 144.3 |
| 3 | Paced | 4,096 | 4,096 | 4,094 | 22 / 2 | 161.7 / 32.7 |
| 4 | Full | 4,096 | 4,096 | 4,094 | 23 / 2 | 176.7 / 31.1 |
| 5 | Deferred | 3,256 | 3,255 | 3,255 | 842 / 3 | 17,391 / 24.4 |

The concurrent copy deadline is 60 s from the **first offer**,
not from when the writer catches up. The replacement must be
selected before the last due time (65.520 s) with a subsequent
protected reply. The deferred controls cannot pass. Their switch
is an extra publication after the copy (9.11 and 8.13 ms).

| Arm | MiB by 8.192 s | Transfer call (s) | Replies during copy | Switch position / time (s) | Last reply (s) | Joint / with reserve |
|---|---:|---:|---:|---:|---:|---|
| 0 | 0 | 28.286 | 0 | 4,096 / 113.128 | 84.825 | Control |
| 1 | 7,834 | 35.355 | 1,033 | 2,051 / 55.792 | 99.705 | No / no |
| 2 | 3,991 | 61.846 | 2,359 | 2,360 / 61.862 | 97.454 | No / no |
| 3 | 4,076 | 52.113 | 3,236 | 3,238 / 52.126 | 65.531 | Yes / no |
| 4 | 11,058 | 20.018 | 1,229 | 2,051 / 32.809 | 65.531 | Yes / no |
| 5 | 0 | 27.527 | 0 | 4,096 / 110.621 | 83.078 | Control |

All four concurrent copies submitted at least 3 GiB in the first
window. Those write completions do not themselves show durability.
Both unrestricted copies finished before their first layer was
sealed. The two paced copies instead finished after it. All four
switched during service. Both modes met the joint test once, not
twice. The order and a shared filesystem confound any attribution
of these differences to pacing or to a particular device.

### The queue that the interval samples missed

In arm 2 the eight unanswered counts were `99, 315, 505, 709, 905,
1124, 1319, 1562`. At the deadline 1,561 calls had not issued and
one was in flight. In arm 3 **all eight samples were zero**. Yet
counting at every due time, including the new arrival, found 22
outstanding at offer 3,258. The longest issued operation took
340.46 ms, including 330.35 ms in the ordinary source operation.
Arm 4 peaked at 23; its longest call spent 334.85 of 362.53 ms
selecting the reply. In arm 2 a single 1.586 s operation spent
1.574 s on selection. These observations locate elapsed time,
not its hardware cause. No arm waited for the archive's eight-record
limit. A faster archive worker alone cannot remove this queue.

### What could fit in 16 ms?

Seconds over **all** 4,096 operations, including late completions.
Pair time is publication minus selection; both include sync and
readback. Service also includes capture (0.154–0.193 s) and small
residuals. Worker time runs concurrently and is not additive.

| Arm | Ordinary | Pair | Selection | Total service | Worker | Service minus selection |
|---|---:|---:|---:|---:|---:|---:|
| 0 | 21.712 | 29.390 | 33.522 | 84.814 | 28.854 | 51.293 |
| 1 | 26.996 | 32.538 | 39.960 | 99.693 | 35.005 | 59.733 |
| 2 | 26.346 | 31.265 | 39.634 | 97.443 | 34.669 | 57.809 |
| 3 | 9.651 | 17.231 | 19.477 | 46.517 | 11.562 | 27.041 |
| 4 | 9.313 | 17.619 | 20.190 | 47.283 | 11.742 | 27.093 |
| 5 | 21.240 | 29.143 | 32.521 | 83.070 | 28.831 | 50.549 |

The last column is an optimistic subtraction, **not** a run without
selection. At unchanged other costs, the 10% reserve leaves
58.9824 s of service. Arm 2 would have **1.174 s** left for the
entire selection path: 0.287 ms per offer versus 9.676 ms observed.
Even charging just one eighth of its selection time would yield
62.763 s before any group wait. Arm 1 already exceeds the reserve
by 0.751 s with selection free. A cheaper selector might help but
cannot by itself establish end-to-end headroom. The source, pair,
copy deadline and tail stalls all matter.

## Recovery and costs

Every trial selected generation 1, removed the writer and original
first index and restored from the replacement. Each verified the
same logical result, with store-specific bindings. This is one
history, not 600 GB of independent data.

* The 4,096 operations comprised 1,536 two-event writes, 1,023
  read-only decisions, 512 conflicts, 513 polls and 512 ACKs.
  The last poll left a delivery pending through 26,536, with
  26,535 acknowledged. Every recorded decision was checked for
  presence **before** retry. All retries matched the original
  outcomes, including the old-cut conflicts. The final token
  and pending delivery matched the original.
* Each arm needed 12,288 file syncs and 4,096 directory syncs on
  the reply path, excluding the source and worker's internal
  commits. This includes 4,096 checked selection replacements,
  totaling 727,981–1,249,711 B depending on when the seal entered
  the selection. Initial provisioning and any extra switch are
  separate. Record bodies, witnesses and their two 12 B headers
  totaled 16,065,507–16,066,336 B per arm through 455 slot wraps.
* Each first index was 5,902,336 B with 6,935 rows. Copy, sync
  and readback took 14.06–26.33 ms once the worker closed it.
  The suffix occupied 7,868,416 B after recovery, with 6,933
  rows. Some mutable keys occur in both; the second wins.
  End-to-end rebuild through opening the store took 25.82–30.29 s,
  including another full package restore and 0.49–1.10 s for
  suffix recovery and installation. This excludes comparison
  against the oracle and the subsequent independent audit.
* The [independent audit](../../crates/engine/tests/breakwater/mooring/fairway.rs)
  checked the six ledgers and regenerated **arm 2**, the slower
  paced result chosen by ordinal before the panel. Feed and audit
  pages agreed on 26,536 transactions, 103,072 events and
  **100,000,849,208 logical bytes**. Original transaction retries at
  1, 4,097 and 25,000 also matched. Peak sampled file length across
  the retained trial was 349,112,430,829 B, not a physical allocation
  bound. All generated stores were removed after checking the audit,
  selections, layer digests and scratch inventory.

## Decision

**Pivot away from the serial reply path.** Keep the paid controls
and loss checks. The next design must account for the ordinary
commit, archive and independent selection together. A shorter
directory path, a lower copy rate or delayed replies alone are
not sufficient evidence. [Earlier fused publication](../fused-publication.md)
shared a barrier in a single authority; its two local witnesses
did not supply independent freshness. Do not use the newest visible
pair as a substitute for the selection.

The ceiling on unfinished records is not a ceiling on state.
The two indexes grow with changed keys, the harness retains the
reply inventory and timing marks, and the base transfers and full
audit grow with history. This run keeps two layers and one switch,
not an indefinitely renewable archive. It does not fence a revoked
writer, cover correlated rollback, tolerate power loss, serve
arbitrary schemas or establish production service at 1–10 TB.
