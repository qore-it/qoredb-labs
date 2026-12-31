# Skein: when can two guards share a verified read?

**Keep the complete pack check. Change the cost of finding it.**
On the dispersed Keel interval, verifying each old pack once per
call reduced 4,626 successful file reads to 1,170. This realizes a
credit already given to the [Clasp control](clasp.md), not a second
saving. Smaller packs read fewer body bytes but failed the same
refusal test. Even for the intact triple layout, reuse missed a
loss between the first and second checks inside a call.

[Protocol](skein-protocol.md) · [Mechanism](../../crates/reference/src/next/skein.rs)
· [Trials and costs](../../crates/reference/src/next/tree/pleat/price/skein.rs)
· [Reproduction](skein-replay.md)

## One publication, different read units

Labs `57b0f432` plus this test. Keep the original unstamped version
entries. All five generated Paired stores produced the same 1,542
ordered decisions across 517 publications, with the same early
fork, retries and pending delivery. Before comparing stores, check
each request's intent, replay the complete history after reopen and
verify both copies of every pack. Remove only the random store ID
and its derived intent for cross-store comparison. The
[independent inventory](../../crates/reference/src/next/tree/pleat/price/skein/inventory.rs)
reconstructed predecessor demand from the prior versions of each
entity, verified the ordered positions, caller bases and physical
boundaries, and measured the actual encoded lengths.

The reference writer stages one JSON array of three decisions.
The other physical cuts write `1+2`, `2+1` or `1+1+1` with the
same two copies and checks **per pack**. Install all new order
entries together. One `CURRENT` switch still selects the full
logical triple. This separates the boundary of a shared publication
from the boundary of a checked record, as in the distinction between
[write groups](https://github.com/meta/rocksdb/blob/4735ecb1bdcc26c037cca6ecd0107a07caa5017a/docs/components/write_flow/02_write_thread.md)
and [WAL records](https://github.com/meta/rocksdb/blob/4735ecb1bdcc26c037cca6ecd0107a07caa5017a/docs/components/write_flow/03_wal.md).
No guarantee of another engine transfers to Keel.

Each lookup still checks the selected order path. A cache hit
requires the complete same address, including both locations,
encoding, lengths and digests. The first read checks the full
array, position, domain, outcome and event shape. Retain only
that validated result and only in the current session. The limit
is **64 KiB of encoded packs**, not 64 KiB of RAM: decoded values,
addresses, map and reply storage are extra. Bypass an item that
would overflow the budget. Tests exercised single-item and
cumulative overflow. No bypass or fallback occurred on the healthy
measurement, and the triple cache peaked at 30,100 encoded bytes
in debug. No cache survives a return or root change.

## What happens under loss?

Run the [file challenges](../../crates/reference/src/next/skein/faults.rs)
only on disposable copies. Damage one payload byte of exactly the
same logical member, not a whole file of varying width. Use a
nonpublishing preview and keep a separate healthy tip.

* With one damaged copy of a required pack, the other can serve.
  Damage both copies of the requested member and every arm refuses.
  Damage a neighbour instead: for five combinations of split and
  neighbour the request for the first member still succeeded where
  a whole pack refused. Reading the damaged member fenced the handle.
* Damage the first member on the primary and the last on the
  replica. Neither complete lane works. All three splits could
  assemble all three requested members from mixed lanes. Recovering
  more data is useful, but it is a **different** failure contract.
* Even without a split, remove both files **after** a successful
  first check. A second lookup in that session used the cached copy;
  the unshared path failed. The next call failed in both. A cache
  can prove what was checked earlier, not new media availability.
  None of these probes published a write on damaged storage.

The [finite comparison](../../crates/reference/src/next/skein/loss.rs)
holds damage fixed throughout a request. Each of two lanes has
three independently good or bad members. Across 64 masks and seven
nonempty requests the whole rule accepts 105 of 448 cases per cut.
There were no additional refusals; these are **additional accepts**
relative to requiring one intact lane:

| Physical cut | Demand only | Of which mixing suffices even checking all units | Only by skipping units |
|---|---:|---:|---:|
| 3 | 0 | 0 | 0 |
| 1+2 | 90 | 42 | 48 |
| 2+1 | 90 | 42 | 48 |
| 1+1+1 | 174 | 84 | 90 |

Requiring **all** members on **one** lane exactly recovers the
original verdict. On the all-good input, if neither lane has
been entirely checked, choose one unobserved damaged member in
each lane. The same observations now require refusal. Only 15 of
64 observed subsets certify success; the minimum is three cells.
This is not a byte bound for arbitrary coding, a fault frequency
or a proof for concurrent loss. It assumes no additional fresh
availability evidence.

## Hindsight cannot move an ACK

Each of the 257 dispersed triples starts at the previously published
main head `771 + 3g` for zero-based group `g`. Even two triples
fit in eight recovery positions, but the second caller could not
have supplied that base before the first completed. The
[grouping oracle](../../crates/reference/src/next/skein/oracle.rs)
minimizes the byte cost of the union of prior triple packs for
windows of one or two adjacent submissions. Reject a join if a
later base requires an earlier decision in that window. On this
trace **no such join is legal**. Ignoring the dependency would
save 419,628 B over 31 joins in the shared triple run. No wait
or future hit is credited to the real control.

Separately, let each of the 514 *source* triples choose its own
cut with hindsight. A JSON unit of `n` decisions costs their
individual encoded sizes plus `n+1` bytes. Read any demanded unit
once per publication. For a source written in this interval add
four times its encoded size (two writes, two checks). Earlier
construction belongs to the first interval. Sum the minima per
source; give away extra order and control work in this relaxation.
Using the same triple store for every counterfactual:

| Cut | Reads | Read B | New writes and checks B |
|---|---:|---:|---:|
| 3 | 1,170 | 3,704,182 | 6,228,004 |
| 1+2 | 1,386 | 2,407,478 | 6,229,032 |
| 2+1 | 1,386 | 2,735,247 | 6,229,032 |
| 1+1+1 | 1,602 | 2,107,657 | 6,230,060 |

Demand alone permits 8,336,144 B with cut counts `74/183/0/257`
over **all 514 triples**, including ties and unused packs. Under
the whole-lane rule every touched triple needs every member. Each
split only adds array framing. The optimum is **9,932,186 B**, the
original unsplit cost. The apparent 1,596,042 B opportunity buys
a changed refusal rule. Do not train a placement policy on it.

## The remaining price is mostly at the leaf

The following are **separate actual runs**, not the oracle's
single-store counterfactuals. Debug, dispersed interval, bytes
except where stated. Random domain IDs affect lengths. Raw is
logical file traffic, not device timing. The Paired charge shares
verified selected pages and packs once per publication for *all*
arms, charges touched index blocks at 4 KiB and retains actual
non-index bytes. The [Pleat](pleat.md) rows are layout models.

| Charge | No cache | Shared 3 | 1+2 | 2+1 | Singles |
|---|---:|---:|---:|---:|---:|
| Pack reads | 4,626 | 1,170 | 1,386 | 1,386 | 1,602 |
| Pack input | 24,658,098 | 3,704,182 | 2,411,710 | 2,744,443 | 2,118,871 |
| New page versions | 12,591 | 12,591 | 12,622 | 12,622 | 12,715 |
| Pack / index file syncs | 514 / 1,428 | 514 / 1,428 | 1,028 / 1,529 | 1,028 / 1,529 | 1,542 / 1,616 |
| Raw | 123,214,782 | 102,252,128 | 103,509,484 | 103,850,565 | 104,760,312 |
| Paired with equal sharing | 176,138,545 | 176,122,787 | 176,987,097 | 177,328,568 | 179,426,722 |
| Pleat, free packing | 64,047,409 | 64,031,651 | 62,667,737 | 63,127,992 | 65,566,114 |
| Ideal renewal, full order | 39,278,908 | 39,263,150 | 38,620,002 | 38,961,293 | 38,289,464 |
| Ideal, only required order leaves | 39,205,340 | 39,189,582 | 38,282,244 | 38,623,535 | 37,712,018 |
| Ideal, predecessor order lookups free | 34,171,330 | 34,155,572 | 33,192,410 | 33,533,863 | 32,804,948 |

The first fill had three pack reads and no predecessor calls. Its
raw shared-triple / singles totals were 21,217,541 / 22,397,100 B.
Splitting every triple grew the first interval's new logical page
pairs from 336 to 399 and the next interval's from 614 to 680.
The dispersed singles arm wrote 15,040,141 B of index frames and
533,026 B of control files versus 14,619,625 and 397,220 B for
shared triples. The smaller packs do not get free directories.

The three ideal rows separately optimize the earlier one-base
renewal bound with free recipes, unrounded transfers, no placement
fee and a cold start per publication. They differ **only** in
which predecessor order reads remain. Remove call spans, not page
IDs. A page also read by an update is still paid. For the middle
row retain the terminal leaf of each successful order seek. The
shared triple had 13,878 order calls and 1,170 distinct additional
leaf reads after sharing. Removing upper navigation saved only
73,568 B; removing those leaves as well saved **5,034,010 B**.
These are differences between optimistic optima, not independent
savings a writer can simply collect.

The entire planning envelope is **34,247,640 B** per 771 decisions
at 180,100/s and 8 GB/s. Even the most generous leaf-paying split
missed by 3,464,378 B. The full triple's no-navigation row leaves
92,068 B in debug and 44,794 B in release, before proof of the
current address or any other joint duty. Unlike [Clasp](clasp.md),
this arm pays for the bodies but carries no redundant live stamps.
This changes the optimistic boundary, **not** the conclusion that
the tested storage path is unfunded.

## Recovery and limits

Four child exits on the three-file-pair layout reopened with none
of the fresh decisions after a partial or fully staged write, and
all three after selection or before ACK. Earlier positions and
both copies verified. A separate move of position two in each arm
changed encoding, retired only its selected physical pair and
preserved replay and direct reads after reopen. In the shared triple
run the modeled Pleat restart walk peaked at 99 records / 84,785 B
in the second interval. Do not confuse physical records with the
eight logical positions allowed for recovery.

More order entries increase per-owner metadata, replacement and
proof work. The cache is bounded per session, not a persistent
directory. Splitting does not remove [Keel's fixed limits](keel.md#growth-and-scope)
or supply an address transition, concurrent reader fences, secure
erasure or independent custody. Local SSD and EBS still need matched
service and failure evidence. No NVMe scratch copy, S3 or RustFS
service was credited. The trials imply no deployed setting, change
to P001 or field approval.
