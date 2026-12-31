# Capstan: where does a protected reply wait?

**The slots reduced publication time in both comparisons, but failed
the repeatability requirement.** They returned 234 of 512 replies by
the first deadline and all 512 by the second. All four protected
arms recovered after losing the source during transfer. That is a
recovery result, not a reliable service rate.

[Frozen comparison](capstan-protocol.md) · [Reproduce](capstan-replay.md)
· [Writer](../../crates/engine/src/backup/stillwater/mooring/archive.rs)
· [Slots](../../crates/engine/src/backup/stillwater/mooring/capstan.rs)
· [Clock](../../crates/engine/src/backup/stillwater/mooring/capstan/pace.rs)

## What changes

The earlier [Mooring](mooring.md) test replied to 217 of 512
operations by the deadline. Its archive worker trailed by at most
two operations, while 294 offers had not even been issued. The
question is whether a different publication path can sustain the
original arrivals. The old numbers are motivation, **not** the
control measurements for this comparison.

The ordinary arm uses the same guarded writes, old-cut conflicts,
read-only decisions, consumer polls and acknowledgements. It
does not protect later work from source loss. Its purpose is to
show what the underlying operation costs while the base transfers.
The two protected alternatives keep the same checked row images,
admission rule, background merge and expected latest receipt:

* **Files:** write a new change record, sync it, rename it, sync
  its directory and read the selected bytes back. Repeat that
  sequence for the latest witness. Delete an earlier change file
  only after its rows and position have been applied and checked.
* **Slots:** create two files, one in each directory. Size, sync
  and sync the directory for each before use. Store record and
  witness at matching offsets in their own files. Start the two
  writes independently and require both file syncs and both
  readbacks before replying. There is no rename or directory sync
  per operation. The files are on **one** filesystem, not proof of
  independent lanes or custody.

The body gets nine 266,240 B slots and the witness nine 4,096 B
slots. Together their logical span is 2,433,024 B. Setting the
length does not prove those blocks are allocated. Every slot
starts with the exact 64-bit ordinal and a 32-bit length. Old
trailing bytes do not count. Each pair adds 24 B, or 12,288 B per
512 operations. The change record still cannot exceed 256 KiB.
These are **postimages**: the final stored values of the rows an
operation changed. They are not a second stream of caller requests.

## What protects the previous reply

The source and archive each have one owner. With `n` protected and
`a` already applied, `n − a` must be less than eight to admit one
more. The next slot is `(n + 1) mod 9`. It cannot hold any of the
positions `a + 1 … n`. Even a torn attempt at the next position
cannot overwrite a needed predecessor. The applied position moves
atomically with the indexed changes. Verifying and retiring a record
is not the same as reclaiming the whole archive.

Recovery starts at a separately retained exact latest selection. It
checks the base identity, both slot ordinals, lengths, stored witness,
content digest and chain of prior positions down to the archive's
cursor. Check the complete suffix before applying it in forward order.
The selected record is also checked if the archive already caught up.
Do not take the largest readable ordinal as authority.

The [small tests](../../crates/engine/src/backup/stillwater/mooring/capstan/tests.rs)
crossed multiple wraps, refused the ninth outstanding operation,
kept all eight records through a torn future write, and rejected
one-sided, stale, malformed and truncated evidence. A read-only
witness descriptor forced an actual publication failure. The local
decision existed but had no protected reply; the owner stopped and
the preceding reply still recovered. This does not turn an unknown
outcome into an abort.

The caller's retained selection is an assumption, not a mechanism
for keeping an external service current. [Watchpost](watchpost.md)
shows what a joint rollback can hide. [Jetty](jetty.md) separately
interrupts the real receiver using the files control. Its failure
results do not prove power-loss safety or slot availability.

## What the clocks include

Each fresh restore starts at the same verified, pre-service base.
No two copies serve concurrently. An ordinary operation includes
the database's own commit or subscription work, not a count of
internal redb syncs. Capture includes serialization and digest work.
Publication includes dispatch, writes, syncs, names where required
and comparison reads. Residual time closes issued-to-reply service.

Sync and readback are **inside** publication. For the two concurrent
slot intervals we charge the union of time inside either sync, then
only the readback time not already covered by a sync. Archive apply
is on a separate worker: never sum its elapsed time with foreground
service. The setup clock covers gate and slot initialization, not
the seed restore or initial construction of the overlay. Bootstrap
and each new source require transfers outside the offer window.

## One base, five runs

One new generated Scan history reached 25,000 transactions,
100,000 events and **100,000,000,000 B** of retained logical
payload. It used [Breakwater's compressible fields](breakwater.md#what-the-100-gb-means)
and stored 25,482,051,888 B of frames. A single protected package
was provisioned before service. Each trial used a fresh restore
from that package, the same 512 operations and a separate transfer
to a new private recovery directory. The arms ran serially. The
second comparison reversed their order. Do not add these histories
or treat the copies as independent storage.

Offers were due every 16 ms. The deadline was **8.192 seconds**
from the first due slot, not from the last issue. Count 192
two-member writes, 127 read-only decisions, 64 conflicts, 65 polls
and 64 acknowledgements. Only 105,789 logical bytes were added.
The worker was deliberately given 510 operations: leave the last
two protected and unapplied for recovery.

| Arm in order | Issued | Replied | Applied | Late replies | Unissued at deadline | Peak unapplied bound |
|---|---:|---:|---:|---:|---:|---:|
| 0 ordinary | 512 | 512 | — | 0 | 0 | — |
| 1 files | 230 | 229 | 229 | 283 | 282 | 2 |
| 2 slots | 235 | 234 | 233 | 278 | 277 | 3 |
| 3 slots | 512 | 512 | 510 | 0 | 0 | 2 |
| 4 files | 265 | 264 | 264 | 248 | 247 | 2 |

The first three count columns stop at the deadline. Each missed
arm had one issued call still waiting then. Later folds numbered
281, 277, 0 and 246 respectively for arms 1–4. All 512 replies in
each run occurred within the transfer call. This is not evidence
that a physical I/O was active every instant.

| Arm | Scheduled p99 (ms) | Issued p99 (ms) | Max start delay (ms) | Finish (s) | Transfer (s) |
|---|---:|---:|---:|---:|---:|
| 0 | 2,384.871 | 12.984 | 2,418.563 | 8.180 | 36.321 |
| 1 | 8,572.997 | 61.982 | 8,579.659 | 16.777 | 35.971 |
| 2 | 7,387.410 | 139.006 | 7,388.567 | 15.542 | 33.578 |
| 3 | 53.650 | 51.947 | 52.376 | 8.183 | 23.507 |
| 4 | 9,804.833 | 258.622 | 9,815.508 | 18.014 | 28.824 |

Even the ordinary arm, which caught up by the deadline, had a
2.38-second scheduled p99. An end-of-window count is not a latency
bound. The two slots runs differed substantially even without a
policy change between them.

### Attribution

Elapsed seconds summed over all 512 calls, including late replies.
The first three phase columns plus rounding and residuals give
service. Setup and gaps between calls are not service. The last
three columns are nested or concurrent, **not** additional time.

| Arm | Source | Capture | Publication | Service | File sync | Directory sync | Worker apply |
|---|---:|---:|---:|---:|---:|---:|---:|
| 0 | 4.794 | 0 | 0 | 4.794 | 0 | 0 | — |
| 1 | 4.083 | 0.030 | 12.660 | 16.775 | 7.716 | 4.853 | 5.293 |
| 2 | 7.462 | 0.035 | 8.043 | 15.540 | 8.003 | 0 | 9.468 |
| 3 | 1.577 | 0.023 | 2.074 | 3.674 | 2.031 | 0 | 1.621 |
| 4 | 4.227 | 0.029 | 13.754 | 18.011 | 8.118 | 5.543 | 5.363 |

Files made 1,024 file and 1,024 directory syncs per run. Slots
made 1,024 file syncs and no directory syncs in the measured path.
Setup also synced the common parent after making both directories;
files then paid one file and one directory sync for the initial
tip, slots two of each for the fixed files. The worker's redb
commits, ordinary database commit and retained test receipt are
not included in the publication syscall count. Measured gate
setup times for arms 0–4 were 5.893, 12.145, 27.101, 5.819 and
10.667 ms. The five setup restores took 20.40–33.52 s each.

* In the first pair, publication saved 4.618 s (36.5%), but the
  ordinary part took **3.378 s longer**. Service improved by 1.235 s
  and just five more replies arrived on time. Issued p99 worsened.
* In the reversed pair, publication saved 11.680 s (84.9%) and
  ordinary work also took 2.650 s less. All 512 replies arrived.
  We cannot attribute the change in ordinary cost to slots alone.
* The slower slots arm spent 7,497,299 µs in service outside
  publication. Even granting no scheduling gaps and holding other
  work fixed leaves only **694,701 µs** for all publication, about
  **1.36 ms per operation**, against 8,042,634 µs observed.
  This is a conditional budget, not a prediction that removing a
  sync saves its measured time. A faster encoder alone cannot cover it.

### Source loss and space

For each protected arm, save the expected latest receipt, close
and delete the generated source, then check the receiving partial
**before** joining the transfer. Only after a matching full restore
may the archive materialize in that private directory.

| Arm | Received at observed loss (B) | Change + witness + headers (B) | Readback (ms) | Merge on recovery (ms) |
|---|---:|---:|---:|---:|
| 1 | 11,633,950,720 | 1,991,165 | 13.673 | 173.956 |
| 2 | 10,467,934,208 | 2,003,446 | 3.220 | 162.350 |
| 3 | 11,248,074,752 | 2,003,447 | 3.421 | 151.396 |
| 4 | 16,386,097,152 | 1,991,258 | 14.937 | 174.379 |

Each partial was smaller than the 26,844,598,272 B base payload.
These are apparent lengths after deletion, not durable byte
watermarks. Each archive file was 2,994,176 B; the last two
decisions had to be applied and **1,749** indexed rows installed.
The recovery interval in the table excludes waiting for the transfer
and the later logical audit. Sampled scratch grew to 187,923,056,800 B
with prior comparisons retained. All owned trial files were retired
after verification.

All four protected recoveries reconciled the new feed, outcomes,
retries, old client cuts and consumer progress including the pending
token. A separate full audit on the preselected second slots arm
(3) verified every generated event and retry samples: **25,192
transactions, 100,384 events, 100,000,105,789 logical bytes**.
The consumer had acknowledged through 25,191; 25,192 was pending.

## Decision

Retain the measured comparison. Do not promote slots or extrapolate
the faster run to 1 TB. The large tests exercised loss after all
replies while a restore was in progress, not abrupt power loss,
multi-device failover or the first live enrollment. The generator
and in-memory answer oracle, applied archive and mutable indexes
still cost space. The archive's number of distinct keys grows.
This is an unindexed, unpartitioned test layout with a single
trusted owner, not a service or an externally protected journal.

The same slot count had very different source and sync waits. The
next decision requires a matched way to separate transfer pressure
from foreground persistence on the **same** arrival clock. Keep the
ordinary control, equal durability and a priced transfer completion
requirement. Delaying all transfer until the writer drains would
change the question.
