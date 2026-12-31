# Clasp: a predecessor is not proof that its history is readable

**Reject the shortcut as a replacement for Keel's guard.** With
intact storage, three Paired stores made the same 1,542 decisions.
On the dispersed interval the covered guard avoided all 4,626 old
pack reads. But after losing both copies of an earlier pack, the
shortcut still planned a commit. The full guard refused. No write
was published on that damaged input.

[Protocol](clasp-protocol.md) · [Projection](../../crates/reference/src/next/clasp.rs)
· [Faults](../../crates/reference/src/next/clasp/challenge.rs)
· [Matched price](../../crates/reference/src/next/tree/pleat/price/clasp.rs)
· [Replay and pins](clasp-replay.md)

## What the writer needs

The [planner](../../crates/reference/src/next/guard.rs) needs the
latest version ID, deletion status and prior live ID for a tombstone.
An absent entity is not a tombstone. A delete of a deleted entity
must preserve the original prior live ID. Validation also charges
the **exact serialized length** of each examined version, including
repeated reads. A shorter in-memory projection does not buy the
right to accept a request refused at 64 MiB.

The existing version key supplies the recorded sequence; the event
reference supplies the ordinal and position. In the test-only **Wide**
arm, add `g`, the positive serialized version length, to a live event
reference. A **Covered** writer uses it in place of another order
lookup and a pack decode. Wide still performs the complete lookup,
isolating the cost of the added field. **Original** neither writes
nor uses it. These are private unit-test modes, not creation options.
Non-test Keel still materializes the full predecessor.

All three use the [same branch and floor search](../../crates/reference/src/next/read.rs).
No negative answer comes from a stamp. Same-group changes take
precedence; the original range enumeration and 1,024-candidate
limit remain. Tombstones and unmarked entries fall back to the
pack. A full read or pack audit checks a supplied stamp against the
event. Retry identity, delivery and public reads still require the
original decisions.

This separates data coverage from visibility, as in
[index-only scans](https://www.postgresql.org/docs/current/indexes-index-only-scans.html)
and [MV-PBT §5.4](https://openproceedings.org/2020/conf/edbt/paper_108.pdf).
Neither another system's visibility map nor a verified path in
Keel proves that the referenced copies are accessible **now**.

## Two different failures

1. Commit `a`, then an unrelated `b`. With just the first copy of
   `a` lost, the full guard used the replica. Remove the other copy.
   The full plan now failed, while the covered plan returned the
   same prospective commit as before loss. The preview dropped its
   staged session without selecting anything. The next public read
   of `a` reported corruption and fenced the handle. The two storage
   states have identical observed metadata for the covered guard.
   No predictor using only that observation can distinguish them.
2. A separate faulty-producer fixture supplied a correctly framed
   live charge one byte too small. The shortcut did not detect the
   bad charge; full pack verification did. This differs from damage
   to the selected index bytes, which the path itself rejected.
   Neither checksum verification nor the absence of a physical error
   substitutes for checking how the field was derived.

The [semantic cases](../../crates/reference/src/next/clasp/semantics.rs)
checked all six conditions, first conflict order, stale writes,
repeated deletion and restore, a private fork, exact and changed
retries, relocation, encoding change and pending delivery. Earlier
batch writes invalidated a later empty-range guard. Omitting the
shipping predicate still permitted the wrong business choice on
disjoint keys; faster lookup cannot recover an undeclared dependency.
Repeated reads admitted exactly 64 MiB and rejected one byte over;
the corresponding range checks were 1,024 and 1,025 candidates.

## Same offers and verified reuse

Labs `b419fd9f` plus the test. The first [Tuck interval](tuck.md)
has 257 triples and three metadata publications, the second 257
triples changing 18 dispersed entities each. Real Paired stores,
generated inputs only. After reopen, replay all 1,542 decisions
and check both copies, all selected references and stamps across
514 packs per arm. Normalize only the random domain and its derived
intent after checking each against its own input. Audits and fault
challenges are not healthy foreground traffic.

Give each arm one read of each distinct checked index page and
pack within each publication. Start cold again at the next switch;
the pending delivery is separate. A pack hit requires identical
lane, revision, address, digest and length within the same store.
This is a modeled credit, not a new cache. Keep actual control and
pack output, both copies and separate full verification. Charge
index blocks at 4,096 B each as in [Pleat](pleat.md); pack and
control traffic stays at file bytes. One debug panel follows.

**First fill:** no stamp served a guard. Original index output was
4,552,897 B versus 4,611,397 B covered. Each made 8,823 selected
index calls and three pack reads. The first interval gained 336
homes, the second 614. There were 3,837 then 12,591 changed pages
per arm. Widening values did not change the count-based splits.

| Dispersed interval | Original | Wide | Covered |
|---|---:|---:|---:|
| Selected index calls | 46,672 | 46,672 | 32,794 |
| Pack reads before / after sharing | 4,626 / 1,170 | 4,626 / 1,170 | 0 / 0 |
| Pack bytes before / after sharing | 24,658,098 / 3,711,202 | 24,658,098 / 3,711,202 | 0 / 0 |
| Index output, file B | 14,619,625 | 15,100,297 | 15,100,297 |
| Raw total, file B | 123,214,782 | 125,055,518 | 74,325,451 |
| Shared selected index B at 4 KiB | 59,936,768 | 59,936,768 | 49,991,680 |
| Whole Paired total, 4 KiB model | 176,138,545 | 176,138,545 | 162,464,779 |
| Pleat direct total | 214,383,025 | 214,383,025 | 195,667,083 |
| Pleat with free packing | 64,047,409 | 64,792,881 | 46,441,483 |
| Hindsight renewal, cold | 39,278,908 | 39,919,060 | 31,082,804 |

Measured file bytes fell **39.7%** against Original; modeled Paired
traffic with equal read sharing fell only **7.8%**. The maximum
distinct old pack input within an Original publication was 30,208 B.
The result does not imply a hit across publications or a time saving.
Domain-dependent lengths vary between stores.

## What could pay for the missing check?

At 180,100 decisions/s and 8 GB/s, **34,247,640 B** buys all work
per 771 decisions. Even free inputs and perfect packing of complete
covered frames need 38,258,508 B with the existing writes and checks.
The actual Pleat encoding on the covered trace needs 24,104,960 B of
optimistically packed reads, 7,557,120 B twice for output and checks
and 7,222,283 B of other work. It still misses by **12,193,843 B**.
The model renewed 2,880 bases in each arm, cold-checked at most 99
records per switch, and retained 1,283,598 live index bytes versus
1,227,778 in Original. This is not a free migration or a measured
deployment.

Only the more generous cold renewal bound crosses: grant foresight,
unrounded bytes, free recipes, free placement and free reclamation.
The margin is **3,164,836 B**. On that **same Covered store**, map
the skipped positions to the verified, fixed triples. Restoring
one exact copy per distinct prior pack per publication adds
**3,697,162 B** for 1,170 checks, still giving away all order
navigation. Total **34,779,966 B**, over by **532,326 B**. This
is not an extra charge on the full control. It excludes paying for
the existing full-body check on top of this fixed covered path,
not all possible storage services. The release run also missed:
31,109,018 B plus 3,718,222 B for prior packs, or 579,600 B over.

Keep the complete lookup. A replacement must supply fresh evidence
of the required bytes, not just their former digest. Charge the
operation where it runs, including under correlated loss, movement
and cache refill. Neither independent SSD/EBS custody nor a new
S3/RustFS operation was demonstrated. NVMe scratch is not authority.
The experiment did not extend the eight-decision window, solve
Keel's [growth limits](keel.md#growth-and-scope), change P001 or
qualify an installation.
