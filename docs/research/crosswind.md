# Crosswind: protected replies with another process writing

**Shared-host activity can change the apparent ranking. It does
not explain every stall.** With the copy deferred and no injected
writer, the same design produced scheduled p99 of 6,254 and 27.6 ms
in two runs. In both matched comparisons during transfer the added
writer coincided with a worse p99. But even without that writer,
three long source calls overlapped the receiver's data sync. No
concurrent arm kept the caller queue within eight.

[Required comparison](../shared-host.md) · [Frozen plan](crosswind-protocol.md)
· [Replay](crosswind-replay.md) · [Finding](../findings/crosswind.json)

## What the host comparison changes

[Basin](basin.md) placed long waits inside ordinary source operations
close to copy completion, but did not measure the competing host
work or the receiver's sync interval. [L06](../studies/sync-load-006.md)
had found an effect from adding a competing writer to a different
64 MiB, audit-off workload. It did not test whole-copy recovery.

Here every arm uses the same [paired publisher](basin.md#where-the-durability-wait-moved)
and a fresh writer restored from one verified package. No other
client accesses that database. Two factors vary independently:

* **D** defers the large transfer until the writer finishes and
  the original offer clock closes. The archive, midpoint seal and
  durable reply checks still run. **P** runs the checked transfer
  at 512 MiB/s from the first scheduled arrival and uses the new
  generation when both the transfer and seal are ready.
* **Off** is normal ambient activity. **On** adds one separate
  [process](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/competitor.rs)
  writing to the same filesystem, never to the database. Both
  arms prepare the same private 64 MiB sidecar. Each on slot permits
  one 256 KiB overwrite followed by `sync_data`. Missed slots are
  skipped. The child emits the slot number only after sync returns.
  The parent timestamps each receipt at observation. Pipe delay
  can reduce credited delivery, not extend the deadline.

The test leaves other applications alone. Neither an off arm nor
a low-contention entry establishes exclusive access. The injected
profile measures one kind of storage contention, not the owner's
usual application mix, CPU saturation or memory exhaustion.

## What is on the same clock

The [observer](../../crates/engine/tests/breakwater/host.rs) samples
about every 50 ms. It starts before the offer clock and runs through
the later of the bulk copy and foreground completion. The entry
interval ends at the last observation before the first offer;
it never includes the first injected write. Other intervals use
the surrounding samples. Maxima of instantaneous queue depth and
dirty or writeback memory are sampled lower bounds. Device time
per completed write is an aggregate, not a sync latency. Pressure
and device counters include the test and unrelated activity. The
foreground scheduling counters are for the issuing thread only.

The [timing checks](../../crates/engine/tests/breakwater/contention.rs)
use the individual start and end of each source operation, not the
sum of operations in a pair. Receiver timestamps bracket the
payload `sync_all` and separately the no-replace publication and
parent sync. The intervening time includes checksum comparison,
staging and inspection. Manifest publication follows. Only positive
intersection counts as overlap. A nearby end time does not count.
The host samples are coarser than these spans and cannot identify
which other program, syscall or device caused any particular pause.

Each cell retains the original 4,096 arrivals at 16 ms spacing
and all 2,560 publications. Pair formation remains in scheduled
latency. At most eight callers, 10% active service reserve, the
original end counts and both transfer deadlines are still required.
The deferred arms cannot qualify as concurrent service. Independent
reconstruction happens after the offered load; this test makes no
claim about recovery speed under continued background pressure.

## Eight results in order

One fresh generated Scan store held 25,000 transactions and
100,000 events totaling 100,000,000,000 logical bytes. The frames
occupied 25,482,166,664 B; the verified backup payload was
26,844,598,272 B. Three of four generated fields were repetitive.
Use one base size, not the sum across restores.

Counts are at the original 65.536 s deadline, not after draining.
The target was 4,096 replies and 4,094 folds. P99 starts at the
scheduled arrival. Stalls are **individual ordinary source calls**
lasting at least 100 / 128 ms respectively, including late work.

| Arm | Copy | Extra writer | Low entry | Credited syncs | Timely replies | Timely folds | Peak callers | p99 (ms) | Stalls |
|---|---|---|---|---:|---:|---:|---:|---:|---:|
| 0 | D | Off | No | 0 | 3,794 | 3,792 | 394 | 6,254.2 | 0 / 0 |
| 1 | D | On | Yes | 8,192 | 4,095 | 4,094 | 4 | 40.0 | 0 / 0 |
| 2 | P | On | Yes | 7,948 | 4,095 | 4,094 | 84 | 1,270.0 | 1 / 1 |
| 3 | P | Off | No | 0 | 4,096 | 4,094 | 21 | 47.9 | 1 / 1 |
| 4 | P | Off | Yes | 0 | 4,096 | 4,094 | 20 | 53.6 | 2 / 2 |
| 5 | P | On | No | 7,014 | 3,767 | 3,765 | 363 | 5,728.1 | 11 / 7 |
| 6 | D | On | Yes | 8,186 | 4,079 | 4,077 | 27 | 392.5 | 0 / 0 |
| 7 | D | Off | Yes | 0 | 4,096 | 4,094 | 8 | 27.6 | 0 / 0 |

All four on cells exceeded 4,096 completed syncs and delivered
at least 726 in every 8.192 s interval, above the 256 minimum.
Total credited payload was 8,215,592,960 B across 31,340 completed
overwrites, not growth in the 64 MiB file or physical device bytes.
All eight timelines had valid counter coverage. The longest
sample gap was 52.866 ms against 250 ms. No background load was
inferred from a process merely existing.

### The result reverses with the starting conditions

With the copy deferred, adding the writer appeared to *improve*
p99 in 0 → 1 and worsened it in 7 → 6. In arm 0 the device was
already busy 98.7% of the entry interval; in arm 1 it was at 0%.
The two off arms alone differed by **227×**. This does not show
that adding writes made the database faster, or that an unrelated
process caused arm 0's activity. Setup and kernel work can also
affect the samples. Arms 7 and 6 were the only matched pair where
both entries met all low-contention thresholds. Their p99 rose
from 27.6 to 392.5 ms with the extra writer.

With the copy active, matched off → on comparisons were 3 → 2
and 4 → 5. Both showed worse p99 with added work, but the first
had one source stall on each side. In the second, the busy run
also began with higher ambient CPU activity. Only **one of four**
pairs showed both a higher p99 and more source stalls. The frozen
three-of-four prediction failed. Do not mix entry conditions or
claim a repeatable penalty for this load. A complete low-entry
matrix was **not** obtained.

| Arm | Entry CPU / device busy (%) | Window CPU / device busy (%) | I/O full pressure (%) | Peak sampled in flight | Dirty / writeback peak (MiB) | Writer scheduler wait (ms) |
|---|---:|---:|---:|---:|---:|---:|
| 0 | 12.0 / 98.7 | 10.0 / 97.5 | 4.98 | 257 | 370 / 46 | 380.1 |
| 1 | 0.2 / 0.0 | 0.4 / 91.6 | 22.72 | 23 | 8 / 3 | 101.1 |
| 2 | 0.2 / 0.0 | 0.7 / 64.4 | 14.76 | 3,035 | 3,727 / 3,111 | 112.3 |
| 3 | 0.3 / 5.8 | 0.8 / 51.3 | 4.84 | 2,684 | 3,693 / 3,071 | 100.8 |
| 4 | 0.3 / 0.0 | 1.5 / 51.6 | 3.57 | 2,761 | 3,711 / 2,632 | 177.7 |
| 5 | 21.6 / 4.6 | 16.9 / 89.4 | 5.78 | 2,055 | 3,669 / 3,425 | 219.9 |
| 6 | 1.3 / 6.3 | 0.7 / 54.8 | 7.46 | 541 | 5 / 1 | 102.8 |
| 7 | 0.4 / 1.3 | 0.3 / 46.0 | 5.37 | 19 | 31 / 0 | 82.5 |

Arm 3 missed low entry on I/O full pressure (16,983 µs over
1,007,324 µs); arm 5 missed on CPU. During the offer intervals
CPU some pressure remained below 0.63% and memory some pressure
below 0.23%. These are aggregate observations, not isolation or
proof that memory or scheduling played no part.

## Direct overlap, not just proximity

All four P arms submitted at least 3 GiB by 8.192 s. They selected
the replacement before the last due time with subsequent replies.
Only 3 and 4 met the joint deadlines; neither had queue reserve.
No arm waited at the archive cap. At most five decisions were
unmerged. The D controls deferred the entire receiver sync until
after all replies, and cannot pass the combined test.

| P arm | Copy done (s) | Data sync span (s) | Publication (ms) | Longest source call (ms) | Of that inside sync (ms) | Stalls overlapping sync / total |
|---|---:|---|---:|---:|---:|---:|
| 2 | 53.445 | 52.070–53.388 | 7.82 | 670.48 | 670.48 | 1 / 1 |
| 3 | 51.966 | 51.618–51.944 | 2.26 | 225.26 | 225.26 | 1 / 1 |
| 4 | 52.064 | 51.747–52.042 | 1.77 | 150.38 | 150.38 | 2 / 2 |
| 5 | 61.413 | 59.430–61.353 | 5.00 | 1,753.61 | 0 | 1 / 11 |

The publication column ends with the destination parent sync;
the copy deadline also includes publishing the new manifest.
No D source call reached 100 ms, yet D could still build a large
queue. All four P runs had at least one such call during data sync.
In the sample brackets around the longest calls in 2, 3 and 4, the
issuing thread accumulated only 0.127, 0.343 and 1.449 ms of
scheduler wait. In 5, ten of eleven long source calls fell outside
data sync. Its longest was at 43.772–45.526 s. Receiver sync is a
credible interference point, **not a complete explanation**.

## Recovery and decision

After source and first-index deletion all eight recovered exactly
two pending archive records and installed 6,935 prefix and 6,933
suffix rows. All decisions, retries, feed entries and consumer
checks reconciled. The [audit](../../crates/engine/tests/breakwater/mooring/crosswind.rs)
validated the eight ledgers and raw timelines. It regenerated the
first loaded paced restore, arm 2, matching 26,536 transactions,
103,072 events and **100,000,849,208 logical bytes**. The consumer
had acknowledged through 26,535 with the original delivery pending
at 26,536. Peak sampled file length totaled 295,991,328,641 B.
Generated stores and private timelines were retired after checking
the inventories, hashes, audit and retained summaries.

**Keep the paired test, not a causal or capacity claim.** The next
design must address long synchronous waits both during and outside
receiver finalization while retaining the original safety boundary.
There is no evidence here to waive an earlier failure or assume a
faster hardware profile. See the [retrospective](host-retrospective.md)
before discarding or reviving a timing-sensitive option.
