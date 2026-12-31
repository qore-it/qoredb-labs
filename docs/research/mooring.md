# Mooring: recovery succeeded, the writer missed the schedule

**Only 217 of 512 operations received a protected reply in the
8.192-second window.** All 512 ultimately completed during a transfer
of the existing base. After we deleted the generated source, the
recovered store matched every tested outcome and the full audit
covered **100,000,105,789 logical payload bytes**. Keep the recovery
control, not this way of issuing a reply.

[Protocol](mooring-protocol.md) · [Replay](mooring-replay.md) ·
[Owner and oracle](../../crates/engine/src/backup/stillwater/mooring.rs) ·
[Paced transfer](../../crates/engine/src/backup/stillwater/mooring/trial.rs)

## A different starting condition

[Lifeline](lifeline.md) withheld all four replies until its first
image was verified. It also digested the whole feed to publish a tip.
[Breakwater](breakwater.md) moved the large immutable prefix out
of the final snapshot but still had to rebuild the mutable indexes,
and refused a ninth new frame. Here, as in [Live 010](live-010.md),
the owner **already has** a protected starting copy. This is not a
method of enrolling an existing busy store.

We generated a fresh 25,000-transaction, 100,000-event Scan store
using the same four 1 MB fields per transaction as Breakwater.
Its 100,000,000,000 B of logical data compressed to 25,482,189,965 B
of frames. We installed a consumer at the end and closed the source
**before admitting service** to build and verify a 26,844,598,272 B
ordinary backup payload. Bootstrap therefore pays for a full source
read, package write, package verification and exclusive source access.
These were not charged as foreground operations.

After reopening the source, one thread transferred the already
verified base into a fresh private restore directory. It ran the
ordinary checked restore, not a copy of a live database file. The
closed destination had no serving writer. The original continued
accepting calls. A separate worker maintained an indexed archive of
the changes since the base.

## What a protected reply means in this test

1. There is one serialized owner and no other mutator. Before
   accepting another operation, compare the last protected position
   with the last applied archive position. Refuse before the source
   mutation if eight are outstanding. A failed capture blocks
   further work instead of allowing a hole in the sequence.
2. For a new guarded decision, [copy the exact changed rows](../../crates/engine/src/backup/stillwater/mooring/rows.rs)
   from a single snapshot before admitting the next operation.
   Include the header, retry entry, outcome and, for writes, frames,
   entities, history and event time. For delivery or acknowledgement,
   include the selected consumer row, not just the business head.
   No scan of prior business events constructs the tip.
3. [Persist a bounded change record](../../crates/engine/src/backup/stillwater/mooring/archive.rs)
   linked to its predecessor. Publish the new position and digest in
   a separate directory. For **each** file, write a fresh temporary,
   sync it, rename it, sync its directory and read it back. Only
   then return success to the harness. That is four file/directory
   syncs per operation beyond ordinary publication, plus initialization
   and the archive's own transactions. The cap is 256 KiB per encoded
   change. This is not support for arbitrary maximum-size inputs.
4. The worker checks the next record and atomically commits the
   changed key/value images and applied position in a private redb
   index. It reads the rows back before removing the consumed file.
   Acknowledging the caller need not wait for that fold. The
   index keeps only the latest value for a mutable key, but the
   number of distinct changed keys grows with activity. Removing a
   file is not proof of durable space reclamation.

The proof depends on this exact insert/update workload and schema.
No index maintenance, ranked text, forks, tier movement or unobserved
mutations are allowed. The caller comparison keeps original
requests and responses in memory. It is not the recovery input.

## A small archive queue hid a large caller queue

The release run offered one operation every 16 ms, preserving late
slots on the original clock. The source received 192 two-member
writes, 127 read-only decisions, 64 stale conflicts, 65 delivery
polls and 64 consumer acknowledgements. The last poll deliberately
remained pending. These are **operations**, not 512 commits of
application data, and the new workload added only 105,789 B.

| Observation | Result |
|---|---:|
| Scheduled by the deadline | 512 |
| Issued by the deadline | 218 |
| Not issued / issued without reply at the deadline | 294 / 1 |
| Protected replies / archive folds by the deadline | 217 / 217 |
| Late replies / folds after the deadline | 295 / 293 |
| Upper bound on protected but not yet folded | 2 |
| Scheduled-to-reply p99 | 14,004,599 µs |
| Issue-to-reply p99 | 305,241 µs |
| Maximum delay before issue | 14,010,097 µs |
| Operations overlapping the next due slot | 511 of 511 |
| From first due slot to last reply | 22,205,663 µs |
| Base transfer call | 29,727,493 µs |

All 512 replies fell inside the transfer call. The worker had
applied 510 records before the last issue, but most of that work
was **late**. The test withheld the last two records from the worker
to force a real recovery suffix. It did not pause the arrival clock
or move the deadline. At that deadline the rate was 26.49 replies/s
against 62.5 offers/s. Even matching this one window with the same
finish work would require cutting the completion span by a factor of
2.71. These are local observations on a shared host, not a device
benchmark or an application SLO. They do not isolate sync, transfer,
serialization or indexing as the cause.

## What survived

Change records totaled 1,912,893 B, largest 6,870 B. The 512
replacement witness bodies added 80,276 B, excluding initialization.
Together that is 3,893 B per operation before filesystem overhead,
verification and overlay work. The overlay was 2,609,152 B at loss.
The original, base and new transfer each occupied a file length of
26,844,598,272 B. Including the overlay those four files alone
account for 80,536,403,968 B at coexistence, not a peak disk bound.

After transfer and writer completion we saved the final expected
receipt separately for the loss check, closed and deleted the source.
Recovery compared the visible witness with that retained selection,
verified the two outstanding records back to the applied cursor,
then folded them in order. No user operation had to be re-decided.
The restore still had to install **1,749** indexed row values in
private batches of at most 64. Two outstanding records do **not**
mean two rows to restore or constant recovery work.

All 383 guarded results matched on lookup and exact retry, including
conflicts submitted from a client cut older than the base. Feed
contents and consumer progress matched. The consumer had acknowledged
through 25,191; the original delivery through 25,192 was pending
and redelivered with its token. A [separate full walk](../../crates/engine/tests/breakwater/mooring.rs)
reopened the recovery copy, regenerated every payload, reconciled
the audit and feed through **25,192 transactions and 100,384 events**
and replayed three old request IDs without another publication.

The [small controls](../../crates/engine/src/backup/stillwater/mooring/tests.rs)
stalled all folds and refused the ninth admission without a new
outcome. After an aborted fold and reopen, exactly eight unmerged
records recovered. A missing, changed or reordered record, a foreign
base and an older local selection at an unchanged event head all
failed against the expected position.

## Stop and reopen

The original was lost **after**, not during, the protected-base
transfer. The fixture used same-host files and a retained test
receipt. It did not survive a device loss, prove monotonic storage,
exercise power failure, or demonstrate safe service activation.
It assumes the previously folded index and latest witness remain
trustworthy. No repeated full-base rotation or garbage collection
of the base was demonstrated. The last two folds and the full audit
are not evidence of sustained throughput.

Do not optimize just the worker's merge rate. It kept up with
the slow issuer. Require a different protection dependency that
can absorb the offered work while preserving exact nonwrite and
consumer state, a separately recoverable selection and a bounded
backlog through the next replacement. A 1 TB run of the same
schedule would not establish that change.
