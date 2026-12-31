# Breakwater: a 100 GB copy with short reads of the immutable frames

**The two images agreed on all 266,402 rows.** A generated ordinary
store retained **100,000,000,000 logical payload bytes** before the
copy. Under the existing writer, two more writes made it into both
images; a third and a consumer acknowledgement deliberately did not.
The restored image passed a full history audit and an independent
comparison against the generator. The current production release
does not have this backup path.

[Plan](breakwater-protocol.md) · [Reproduce and verify](breakwater-replay.md)
· [Load and check](../../crates/engine/tests/breakwater.rs)
· [Matched copies](../../crates/engine/src/backup/stillwater/breakwater/trial.rs)

## What the 100 GB means

This is one ordinary Scan store on Linux under one trusted owner.
The release run used 25,000 durable transactions of four events each.
Each event has a 1,000,000-byte ASCII value and an effective time.
The keys recur every 4,096 transactions. One field per transaction
uses deterministic pseudorandom printable content; the other three
repeat a structured line specific to the position and field. All
went through normal validation, compression, indexing and commit.
The writer closed at 12,500 and reopened the same history, checking
the identity, counters and last transaction before extending it.

| Observed quantity | Value |
|---|---:|
| Retained application bytes before growth | 100,000,000,000 |
| Stored frame bytes before growth | 25,482,214,837 |
| Application bytes at the backup cut | 100,000,000,017 |
| Original store file after further activity | 26,844,598,272 B |
| Whole-snapshot package payload | 27,918,340,096 B |
| Short-read package payload | 27,918,340,096 B |
| Sampled scratch after a separate restore | 110,599,621,431 B |

The values compress well. This is **not** 100 GB of physical writes,
100 GB of unique information, an application export, or a test of
the earlier P001 mixed-service workload. File lengths are not allocated
blocks. The last row includes both packages and the original, not
a guaranteed upper bound on scratch. The production preflight must
still budget peak coexistence including staging and later work.

## What actually changed

[Stillwater](stillwater.md) reads every table under one database
snapshot. The longest physical read can delay reclamation for the
entire rebuild. The [alternative](../../crates/engine/src/backup/stillwater/breakwater.rs)
uses an invariant of the unpartitioned store: the sole writer only
inserts a new frame under a new sequence in
[ordinary publication](../../crates/engine/src/commit.rs). The
meaning of a mutable retry record, checkpoint or index is **not**
derived from its event count.

1. Capture the initial store identity, head and frame-byte count.
   Copy consecutive frame rows into a new private staging store in
   batches of at most eight. Read them back under the same source
   snapshot. Check every key and body, retain an ordered digest
   over sequence, length and body, then release the read transaction.
   The open owner and supported schema must still match at each step.
2. After the first batch, commit `between`, subscribe after position
   25,000 and issue a delivery through 25,001. After staging the
   original prefix, commit `before-cut` and a guarded read-only
   outcome. Finish the whole-snapshot control at this point. No
   source mutation occurs between its pin and the final short-read
   method's pin.
3. After selecting the final snapshot, commit `after-cut` and
   acknowledge the pending delivery on the live store. The snapshot
   still supplies the earlier tail, complete catalog, request and
   guarded outcomes, and pending consumer state. A fresh snapshot
   per mutable table would permit [impossible combinations](stillwater.md#why-a-single-read-matters).
4. Close staging. Check its entire frame sequence against the retained
   digest **after** releasing the source pin. Only the closed stage is
   sent to the ordinary packager. The existing copy still refuses
   the open source. Verify both packages before recovery.

| Same cut, no text index | Whole snapshot | Short frame reads |
|---|---:|---:|
| Largest number of distinct frame rows read under one snapshot | 25,002 | 8 |
| Snapshots doing frame-copy work | 1 | 3,126 |
| Frames copied with the final catalog | 25,002 | 2 |
| Rows copied, eight tables | 266,402 | 266,402 |
| Encoded key and value bytes | 25,489,570,754 | 25,489,570,754 |
| Staging commits | 33,306 | 33,306 |

The extra initial inventory read has no frame-copy work. The 3,126
snapshots are 3,125 batches of eight and the two-frame tail. Every
read transaction can still retain a database root; **eight is not a
limit on pinned pages, elapsed time, bytes in flight or lost writes**.
The final source snapshot still spans 241,400 non-frame rows
(7,155,228 encoded key and value bytes) plus two tail records
(673 B of frame values and 16 B of keys). This moves 25,000
frames off the final snapshot, not off the device. Each frame is
still copied and compared. The alternative also reads all staged
frames again to check the digest. Both arms pay for packaging and
verification. These figures do not establish a speedup.

## Evidence against false success

The two closed images independently compared equal on every key
and value in metadata (4), frames (25,002), requests (25,003),
entities (16,385), history (100,002), event time (100,002),
guarded decisions (3) and subscriptions (1). Equal file lengths
would not have established that.

We reopened the original and checked its later position **25,003**,
outcome and ACK. We closed it before opening a fresh restore of the
short-read image. At **25,002** the restored store still had the
earlier read-only decision and redelivered the outstanding batch
with its original token. Three widely separated retries kept their
positions and historical values. Walking the entire restored feed
checked transaction order, regenerated payloads, effective times and
predecessors. A separate audit of the same pages checked indexes,
request bindings and payload totals: **100,002 events, 100,000,000,017 B**.
Nothing in this restore automatically recovers the later write or ACK.

The [small counterexamples](../../crates/engine/src/backup/stillwater/breakwater/tests.rs)
refused another owner, a reopen, a layout switch, stale progress,
missing, altered or extra staged frames and a ninth tail frame.
Cancelling dropped the private stage. This assumes immutable source
frames under the same owner; it does not reread the entire source
prefix at the final cut or exclude hostile storage. The extra
two-package comparison is an offline experimental check, not a
dependency the proposed copier may assume in service.

## Decision for 1–10 TB

Keep short reads of immutable history. **Do not scale this fixed-tail
algorithm by just increasing the fixture.** The first copy is still
linear in history. A ninth append while it runs exceeds the tested
tail limit. A failed copy starts over. The request, history and time
indexes still grow under the final snapshot. The run deliberately
interleaved writes; it did not maintain a sustained arrival rate or
measure service tails, independent media, device failure or power loss.

Require reusable independently verified chunks, bounded catalog
renewal and a protected stream of newer decisions with observed
drain headroom. [Lifeline](lifeline.md) exposes the cost of waiting
for the first image before replying. Neither result licenses a new
production command or a 1 TB extrapolation.
