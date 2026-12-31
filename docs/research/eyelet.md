# Eyelet: keep the compact locator, not a pin on every version

**Reject the direct shortcut.** In the dispersed Keel interval it
eliminated all 13,878 predecessor order-page reads without skipping
any of the 4,626 pack reads. But it read past a damaged order leaf
that made the full guard refuse. Also, copying the initial address
into every version cost more file traffic than retaining the compact
lookup. Keep the latter as an experimental control, not a new format
for existing stores.

[Protocol](eyelet-protocol.md) · [Representation](../../crates/reference/src/next/eyelet.rs)
· [Comparison](../../crates/reference/src/next/tree/pleat/price/eyelet.rs)
· [Replay and pins](eyelet-replay.md)

## Which number is an address?

Keel's logical position orders **decisions**, not only commits.
The same business sequence can have several decisions. A pack
contains one to eight decisions. Its file names use a publication
revision, not a position, and a move can change both revision and
encoding. Division by three works only in the fixed-width comparison.

Compare [Kafka's sparse offset index](https://github.com/apache/kafka/blob/4.4.0/storage/src/main/java/org/apache/kafka/storage/internals/log/OffsetIndex.java#L26-L48)
and [forward search](https://github.com/apache/kafka/blob/4.4.0/storage/src/main/java/org/apache/kafka/storage/internals/log/LogSegment.java#L381-L401):
an index hit can be a starting point, not the requested record.
Here the exact position and contents must match. The
[Bw-tree indirection comparison](https://www.vldb.org/pvldb/vol8/p1298-makreshanski.pdf)
§§2.2.2 and 4.2.2 also separates logical identity from mutable
location. Its memory costs are not device prices for this test.

Start at Labs `b951380c`. Use real Paired stores and four private
test modes:

* **Original** keeps the JSON order and version references.
* **Compact** keeps the paid order search. The order key is the first
  position. Its value uses one byte for count minus one, placement and
  encoding, eight for revision, four for length and 32 for the exact
  digest. The initial canonical JSON digest also binds logical rows.
  For framed packs add the separate logical digest, giving 77 B.
  The only pack is staged first; the two file IDs must be 0 and 1.
  Require reconstruction of the **entire** original descriptor before
  accepting the encoding. The version reference is a 64-bit position
  and 16-bit event ordinal, 10 B total.
* **Wide** adds the original 45 B hot JSON pin to each version,
  using the remaining three flag bits for the distance back to
  the first decision. Still fetch the current order entry and
  reconcile the pins. This isolates the cost of duplication.
* **Direct** uses the identical wider version rows, taking the
  original pin from the checked state path unless the selected root
  diverts it. The reader still loads and verifies a complete copy,
  checks branch, sequence, entity and ordinal, and uses the replica
  on failure. No metadata-only [Clasp](clasp.md) guard and no
  [Skein](skein.md) cache. A **bare** position, including replay or
  an exact retry, always uses the paid order tree.

## When the original pin expires

On a move, publish the replacement order entry and the original
first position's diversion in the **same** root. Keep four distinct
exceptions above a cutoff. On overflow absorb the smallest into the
cutoff. All first positions through that value take the order path,
including any unmoved packs. This conservative overestimate can
lose the entire read advantage. No later move or return to the
original encoding reactivates an expired pin. Only the current
selected copies may satisfy a diverted read. The new interval must
match the old first position, width and logical digest.

This relies on the selected root and correct construction under the
exclusive owner. It does not infer placement from a file's existence
or a [reused attempt](anchor-rank.md). The bounded exception list is
**additional** to the complete order index, not a replacement for
it. The address space still ends at Keel's checked integer limits.
The wire tests admit a width-eight pack ending at `u64::MAX` and
reject the next start. Before exhaustion a wider route would need
explicitly versioned coexistence, checked copy and retirement while
keeping the original cursor. No such migration was demonstrated.

## What broke, and what survived

* **Changed refusal.** In a 40-pack store, damage the first
  non-root order leaf, then preview a write to its old entity.
  The new pack would append on another path. Compact and Wide
  refused. Direct still produced the healthy plan and served the
  point; a subsequent positional lookup failed and fenced the
  handle. No write was published on that damaged input. A valid
  version-bound proof does not establish current readability of
  a separate replay index.
* The [file tests](../../crates/reference/src/next/eyelet/challenges.rs)
  also damaged the selected state path and a neighbouring member
  between reads. Losing the primary used the replica; damage to
  both copies refused. Restoring the retired original files could
  not rescue a missing selected replacement. Repair from one
  surviving copy in Direct read 478 verified pack bytes, wrote
  956 pack bytes, checked both replacements and retired the
  remaining 478 B. Total file traffic was 9,996 B in debug.
* Seven child exits covered partial staging, abandonment,
  selection, retirement, lost ACK and both sides of a cutoff
  advance. A first test assertion expected the `move-last` helper
  to change encoding. It actually preserves Hot/JSON. The corrected
  check distinguishes the selected revision and verifies retirement
  of both old paths. No claim about power failure or hostile rollback.
* In a separate 16-pack fixture nine moves left four explicit
  exceptions and a cutoff at six. Ten of 16 lookups then paid
  for order navigation. Direct paid 102,243 B for moves and
  45,349 B for lookups; Compact paid 101,992 B and 40,749 B.
  The [mixed history](../../crates/reference/src/next/eyelet/history.rs)
  exercised widths 1–8, nonwrites, private divergence, ten moves,
  exact and altered retries, a cursor inside a pack and redelivery
  after reopen. A ninth request was refused without a new head.

## Measured bytes and conditional prices

The matched [Skein history](skein.md) produced the same 1,542
decisions in 517 publications, including the fork and consumer
actions. Check every original intent, replay the history and audit
all 514 packs per arm after reopen. The first growth interval has
no stamp benefit: Original / Compact / Wide / Direct moved
21,235,249 / 16,839,403 / 18,343,263 / 18,349,254 file bytes.
The second interval changes 18 dispersed entities per triple.
The table is from the debug panel; domain IDs affect JSON lengths.

| Dispersed interval, bytes unless counts | Original | Compact | Wide | Direct |
|---|---:|---:|---:|---:|
| Order page calls, including updates | 14,649 | 14,649 | 14,649 | 771 |
| Order input | 27,865,704 | 9,870,264 | 9,870,264 | 568,542 |
| Order output | 1,933,707 | 587,543 | 587,543 | 587,543 |
| All index output | 14,619,625 | 12,176,577 | 14,880,357 | 14,880,357 |
| **Actual file traffic** | **123,251,276** | **98,351,270** | **108,757,838** | **99,475,905** |
| Paired, 4 KiB index + shared reads | 176,154,303 | 168,338,435 | 168,359,759 | 163,216,412 |
| Pleat with free packing | 64,063,167 | 55,084,035 | 59,246,415 | 49,568,796 |
| Ideal cold renewal | 39,294,666 | 31,642,854 | 35,264,748 | 34,522,209 |

Compact reduced file traffic **20.2%** against Original. Direct
saved 9,301,722 order input bytes against Wide. But relative to
Compact, the 45 extra bytes appeared 60,084 times in emitted frames
as leaves were copied, costing 2,703,780 B and the same again for
verification. The wider selected inputs cost another 4,946,580 B
before crediting skipped navigation. Direct lost by 1,124,635 B
on raw files, yet saved 5,122,023 B in the 4 KiB model. This
reversal is not a latency result.

All arms still performed 4,626 pack reads. The conditional prices
credit 1,170 distinct packs and share selected page reads within a
publication. That credit does **not** establish mid-call loss
equivalence. All arms paid full readback, 1,428 index file forces,
12,591 new page versions and 614 new homes. Compact and Direct
each renewed 2,880 bases in the Pleat model; their modeled end
live bytes were 737,546 and 1,051,560. Cold changed-set checks
peaked at 99 records in either, not 99 unresolved decisions.

**Radix control.** Substitute a [dense four-way selector](../../crates/reference/src/next/eyelet/radix.rs)
only for the measured order work. Give it known triples, no
placement changes and the existing root control allowance. On
Compact the 257→514 pack interval required 23,130 lookup visits,
1,200 append reads, 3,918 distinct input nodes after sharing and
1,285 emitted nodes. The projected raw total fell to 92,713,249 B.
Charging each independently addressed node 4 KiB instead raised
it to 180,024,323 B. Neither is a measured radix implementation.
The [explicit tree oracle](../../crates/reference/src/next/eyelet/radix/tests.rs)
checks path sizes and height growth. Variable widths and movement
are covered by the real arms, not by this shortcut.

## What could change the decision?

At 180,100 fresh decisions/s, 34,247,640 B per 771 decisions
uses all 8 GB/s. Only Compact fits the [hindsight renewal
bound](pleat.md#can-better-renewal-decisions-remove-the-shortfall),
by 2,604,786 B in debug and 2,581,149 B in release. Direct missed
even that bound by 274,569 B and 266,690 B respectively. The
bound grants free recipes, unrounded transfers, free placement
and independent optimal refresh schedules. With the actual Pleat
recipes and optimistic packing, even Compact misses by 20,836,395 B
in debug. No tested implementation fits.

Price the least work needed to reconstruct the actual changed rows
and child pins before training a renewal policy. Require cold proof,
bounded base lifetime and the same refusal tests. No shared margin
is reserved here for concurrent search, repair, loss or the other
joint duties. This generated test establishes neither SSD nor EBS
service, independent custody or S3/RustFS behavior. It changes no
ordinary format, production selection or approval.
