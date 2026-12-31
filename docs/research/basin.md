# Basin: select the changes themselves

**The combined selection recovered correctly, but neither paired
trial kept the queue within eight callers.** Both copies finished
within 60 s. One writer replied to all 4,096 offers on time; the
other missed 516. In both, an ordinary source operation alone
occupied the writer for more than the entire eight-arrival budget.
Fewer barriers after the source commit cannot fix those stalls.

[Frozen comparison](basin-protocol.md) · [Replay](basin-replay.md)
· [Exit controls](basin-exits.md) · [Finding](../findings/basin.json)

## Where the durability wait moved

[Fairway](fairway.md) wrote two slots per operation, waited for
both, then independently published which one to recover. That last
step cannot simply be dropped. In [Quay](quay.md) a complete local
pair could be one decision ahead, and in [Lockgate](lockgate.md)
even fully verified backup packages disagreed on the retry registry
at an identical event head.

Keep the original ordinary commit. Instead of putting the latest
digest alone in a separate file, put the exact outstanding changes
there too. One position is an operation, not an event. A read-only
decision, conflict, poll or ACK still costs a position. A two-event
write costs one. All three designs have a single serialized source
and use the same changed rows, private archive and verified backup
transfer. The control here is a fresh Fairway **paced** run, not
a timing copied from an earlier study.

* **Fairway** keeps the paired, pre-sized nine-slot files and
  publishes the selection separately. It needs three file syncs
  and one directory sync per operation beyond the ordinary commit.
* **Single** publishes one self-contained selection for every
  operation. It needs one file and one directory sync and copies
  forward any record not yet confirmed by the archive.
* **Pair** uses the same file but publishes two already-due
  decisions together where the schedule permits it. Each block
  of eight uses `(1,2), (3,4), 5, (6,7), 8`. Poll 5 must return
  before its token can be used at 6. No caller sees half a group.
  The two local operations are still distinct ordinary commits.

### What a selection covers

The [file](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/window.rs)
holds a version tag, a length-delimited selection and up to eight
length-delimited postimages, then the SHA-256 of those bytes.
The selection binds the original package, exact latest ordinal and
content, plus the sealed layer after replacement. Each image names
its exact predecessor. A body is limited to 256 KiB. The whole
file is limited to 2,101,248 B. The old and pending files may coexist.

Before mutation the owner reserves enough unmerged positions for
the entire group. The [publisher](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin.rs)
holds an advisory directory lock, rereads the prior file, checks
its expected digest and chain and keeps all positions later than
the last confirmed fold. It adds the new images, checks the result
and writes a fresh temporary file. File sync, rename, parent sync
and exact readback precede a reply. An error stops the publisher.
These costs include checking and copying retained records again.

The background worker receives the exact bytes checked against
the file. It updates rows and its cursor atomically and confirms
them only after readback. At rotation it starts a new index bound
to the old cursor. As in Fairway, the selected backup is a verified
package and a sealed first index, not one standalone store file.
Neither the copied package nor the sealed index alone permits
switching. The second index can advance past a group boundary
one member at a time. Recovery checks the selected chain against
the cursor **before** applying the remaining records in order.

### What the clock counts

Both members are due before issuing a pair. From the last member's
due time the writer can begin once it is free. The measured active
service interval includes backpressure, both ordinary operations,
capture and the checked publication. It counts once per group.
Each member keeps its own due time and receives the common checked
reply time. Scheduled latency includes waiting to form a pair,
time behind earlier work and service. Peak callers include each
new arrival and all earlier operations still awaiting replies.

The 1,536 pairs each span one 16 ms arrival interval: 24.576 s
of nominal delay across the first members. Some of these intervals
overlap earlier service. `uncovered_formation_ns` counts only the
part after the prior group replied. This is time outside the
active-service measure, not another latency to add to scheduled
p99. The last two protected decisions are intentionally not folded
in any arm. They must be recoverable without the generated primary.

## What happened at 100 GB

One new 25,000-transaction base contained 100,000 events and
100,000,000,000 logical payload bytes. Its frames occupied
25,482,288,778 B. The ordinary backup payload was 26,844,598,272 B.
Three of four generated fields are repetitive. Each arm restored
its own writer from that package. All six transfers ran at the
same nominal 512 MiB/s limit. Counts below are at **65.536 s**.
All calls eventually received a reply.

| Arm | Publication | Issued | Replied | Applied | Max callers / debt | Scheduled / issued p99 (ms) |
|---|---|---:|---:|---:|---:|---:|
| 0 | Fairway | 2,557 | 2,556 | 2,555 | 1,541 / 3 | 30,121 / 120.4 |
| 1 | Single | 2,710 | 2,709 | 2,709 | 1,387 / 3 | 30,614 / 138.1 |
| 2 | Pair | 4,096 | 4,096 | 4,094 | 25 / 4 | 104.3 / 34.0 |
| 3 | Pair | 3,581 | 3,580 | 3,580 | 517 / 5 | 9,056 / 162.3 |
| 4 | Single | 4,066 | 4,065 | 4,064 | 76 / 2 | 1,165 / 20.8 |
| 5 | Fairway | 2,722 | 2,721 | 2,721 | 1,376 / 3 | 30,713 / 56.2 |

| Arm | MiB submitted by 8.192 s | Copy complete (s) | Switch position / time (s) | Last reply (s) | Joint / reserve |
|---|---:|---:|---:|---:|---|
| 0 | 3,694 | 61.697 | 2,358 / 61.720 | 95.786 | No / no |
| 1 | 3,809 | 63.197 | 2,609 / 63.224 | 95.979 | No / no |
| 2 | 4,069 | 52.187 | 3,240 / 52.194 | 65.527 | Yes / no |
| 3 | 4,065 | 57.695 | 3,180 / 57.728 | 74.018 | No / no |
| 4 | 4,036 | 52.509 | 3,209 / 52.531 | 65.982 | No / no |
| 5 | 3,489 | 56.379 | 2,441 / 56.410 | 96.357 | No / no |

All reached the early progress minimum of 3,072 MiB. Submitted
bytes are not proof of sync. The copy deadline includes checking,
publication and the new manifest. Each switched to generation 1
before the last due time, with subsequent replies. None blocked
on the eight-record archive ceiling.

### Why the service saving was not enough

Seconds for all 4,096 operations, including work after the deadline.
Active time includes ordinary work, capture, publication and residual
time. Worker application runs concurrently. The final column counts
the record, witness and selector bytes written outside the source and
worker, including slot headers in Fairway and repeated images in
Basin. It is not physical write amplification.

| Arm | Ordinary (s) | Publication (s) | Active (s) | Uncovered pair wait (s) | Published B |
|---|---:|---:|---:|---:|---:|
| 0 | 23.657 | 71.882 | 95.772 | 0 | 17,364,735 |
| 1 | 34.549 | 60.159 | 94.957 | 0 | 31,983,888 |
| 2 | 10.505 | 13.999 | 24.680 | 23.367 | 18,649,313 |
| 3 | 28.909 | 29.791 | 58.889 | 8.921 | 28,360,039 |
| 4 | 13.015 | 27.243 | 40.435 | 0 | 21,583,789 |
| 5 | 25.426 | 70.689 | 96.342 | 0 | 17,344,141 |

The pairs used 2,560 file and 2,560 directory syncs instead of
Fairway's 12,288 and 4,096 or Single's 4,096 and 4,096. Initial
provisioning, source commits and fold syncs are separate. The
four new-format arms copied forward 15,083,434, 2,395,528,
12,085,997 and 4,847,448 B respectively. They also reread
31,975,654, 18,641,070, 28,349,174 and 21,575,551 B of prior
selections, besides checking every newly written file. Faster
folds reduce how much must be written again.

Relative to Fairway, active service fell **74.2% and 38.9%**.
Relative to Single it fell 74.0% in the first order but **rose
45.6%** in the reverse order. The predicted win against both
controls did not repeat. Ordinary service alone varied substantially;
these are not isolated device or causal estimates.

Both paired arms fit the 58.9824 s active-service budget. In arm 3
the margin was just 93 ms. Adding only the part of group formation
not hidden behind earlier service already gives 67.811 s, longer
than the 65.536 s offer window. The final 516 callers comprised
515 not issued and one in flight. In arm 2 the eight checkpoint
samples showed `0, 0, 1, 0, 0, 0, 0, 0` unanswered, yet the queue
peaked at **25** at offer 3,262.

### A stall before the selection

The longest group in each paired trial was a singleton. In arm 2
it was poll 3,237, issued at 51.794 s. The ordinary poll used
321.255 ms of a 363.494 ms interval. In arm 3 it was read-only
decision 3,176, issued at 54.959 s. The ordinary decision took
2,525.992 ms of 2,698.301 ms. Both occurred while arrivals were
still due. At 16 ms per arrival, even an otherwise empty serial
writer cannot spend 128 ms without a reply and always keep at
most eight callers. Making the subsequent selection free would
not rescue these intervals at their observed source cost.

The two slow groups ended 29.6 and 38.0 ms before the respective
transfer completions. This proximity motivates separating the
receiver's final sync and publication from ordinary commit waits.
It does not identify the cause: these are shared-host elapsed
times, and the trace does not isolate kernel or device activity.

## What survived

Ten small publisher exits selected four old and six new complete
prefixes, never half a pair. We checked each of the nine possible
applied positions in a full eight-record window, including an index
that had folded only the first member of a pair. A stale window
behind the index and a gap ahead of it both refused. The separate
rotation tests exercised an early layer, an early package and a
blocked switch. These are process and file controls, not power loss.

All six large trials deleted the generated writer and original
first index. Recovery used the verified replacement and sealed
index plus the surviving suffix index and necessary selection
files. Each replayed exactly two changes and installed 6,935
first-layer and 6,933 suffix rows. The first layer was 8,835,072 B;
the recovered suffix index was 7,819,264 B. Rebuild through opening
the restored store took 29.48–31.95 s, including another full copy
and 0.93–1.12 s for replay and installation. Reconciliation checked
the feed, all decisions before retry, original retry results,
consumer acknowledgement at 26,535 and the pending delivery and
token at 26,536.

The [independent audit](../../crates/engine/tests/breakwater/mooring/basin.rs)
checked the six ledgers and decoded all four final binary windows,
checking framing, hashes, chain, layer and prior-read byte totals.
The full walk of arm 2, fixed **before** timing, matched 26,536
transactions, 103,072 events and **100,000,849,208 logical bytes**
against regenerated history and audit pages. Peak sampled scratch
file lengths totaled 349,137,609,737 B, not allocated blocks or a
capacity ratio. The one history and six generated trials were
removed after checking the inventory, ledgers and audit pin.

## Decision

**Pivot away from optimizing only the last publication.** Keep
Single as the simpler selected-window control and Pair as a
comparison. Any next design must account for the no-reply interval
of the ordinary source, especially near completion of a concurrent
copy. A per-call or average service estimate cannot bound a burst
of waiting callers. Keep the same deadlines and the eight-decision
ceiling on unresolved work, independently of the caller limit.

The trusted latest path now holds data, not just a digest. Losing
it is a refusal; coherent rollback of that path and the rest of the
archive is not detectable here. The lock is local and cooperative.
This is one layered switch over an already protected, compressible
Scan store. Repeated renewal, fencing, first enrollment, independent
failure domains and application-scale mixed service remain unproven.
The window is bounded but the indexes, original package, trial's
reply inventory, transfer time and full audit still grow. This
does not change a production rate, CLI, format or deployment gate.
