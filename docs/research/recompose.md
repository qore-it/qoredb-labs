# Recompose: what does a smaller receipt actually buy?

**One more direct read can fit. A regional rebuild still doesn't.**
In the dense 2 PB screen, a fresh membership check plus an additional
unamplified directory read moves from **8,069,653,093** to
**7,964,805,810 B/s**. Charging both independently at the same
degraded rate fails. [Dogleg](dogleg.md) tests that assumption.
Even waiving both probes, the [old-input obligation](toll.md) can
exceed the remaining budget. Don't add the two stress cases.

[Protocol](recompose-protocol.md) · [Files](bobbin.md) ·
[Archive prices](../../crates/goals/tests/recompose/archive.rs) ·
[Refresh prices](../../crates/goals/tests/recompose/refresh.rs) ·
[Replay](bobbin-replay.md)

## Where the 16 bytes went

Keep the hot protected record, decision order, intent and event data.
Change only the cold representation of [Slot's particular fields](slot-files.md).
The 24 B membership entry is a scoped 16 B name and an eight-byte
decision ordinal. The 104 B capsule contains both again. In all
variants the **80 B** remainder is scope (1), full intent binding
(32), outcome/order fields (40), event count (2) and conflict (5).

| Capsule | Ordinal lookup | Name lookup after a match |
|---|---|---|
| 104 B | Original name and position in record | Check both again |
| 96 B | Position implicit in array, name in record | Check name and array address |
| 88 B | Position implicit, follow an 8 B stable region/slot handle for the name | Require the handle to point back to the exact matched slot |
| 80 B | **Grant** the missing reverse link for free | Optimistic lower screen only |

Only the reversible link changes which evidence must survive. A
lost name plane can now prevent ordered receipt recovery. A physical
page number would break relocation: the handle needs a stable logical
slot or a paid translation. A scope and the entire name must still
be reconstructable, not guessed from an intent digest. This isn't a
compression guarantee on the 128 B metadata allowance of an arbitrary
domain. If those bytes have other duties, retain the unreduced case.

## Matching service

Use [the same ledger](slot.md#charge-both-planes-once) and recheck
the original 4,805 mask/loss prices per scale. Keep 128 B per hot
position, 100 MB/s useful input, 180,100 fresh checks/s, 200,000
successful points/s, 3×64 MB/s ranges, the separate [clock read and
audit](clock-page.md), 20% reserve, one hot day, one home and two
cold sites missing, growth and target readback, seven-day repair
and monthly audit. Do not give back the original movement charge.
The total caps are 8 and 40 GB/s. No qualification follows from an
aggregate rate or from enough cold writes to supply 450 GB in 900 s.

For a capsule of `w` bytes charge `wN` old and `wT` new bytes,
`512 ceil(N/21)` old membership bytes and `512 ceil(T/21)` new.
This assumes one dense output stream for each, **not** scattered
updates or occupancy achieved by the files. Use 31 cyclic point masks
and 44 triangle/star codes on each of the two receipt planes. Test
all five losses at one layout before minimizing over 60,016 layouts.
The earlier byte-packed 24+104 control without page rounding or clock
reproduces **7,857,642,140 B/s**. Restoring both charges gives the
first row below.

| 2 PB, B/s | One exposed | Two direct | Exposed + direct | Two exposed, same layout |
|---:|---:|---:|---:|---:|
| 104 | 7,977,441,893 | 8,053,004,640 | 8,069,653,093 | 8,195,540,612 |
| 96 | 7,925,018,252 | 8,000,580,999 | 8,017,229,452 | 8,143,116,971 |
| 88 | 7,872,594,610 | 7,948,157,357 | 7,964,805,810 | 8,090,693,330 |
| 80 | 7,820,170,969 | 7,895,733,716 | 7,912,382,169 | 8,038,269,688 |

Here direct means one 512 B sector despite the losses; exposed means
the worst per-class probe count of the selected code. Additional
probes do **not** yet fund storing the directory. Without the separate
clock obligation the 88 B one-exposed case costs 7,755,427,406 B/s.
At 10 PB that case **including** the clock costs 26,644,751,590 B/s.

**Give joined records the same savings.** A complete name, position
and 80 B remainder need 104 B together. Four fit in a single sector,
as for 128 B: 8,011,987,647 B/s with the clock. Dense 104 B values
with a free single-probe address cost 7,846,137,115; charging two
exposed sectors on every check costs 8,069,153,935. With implicit
positions, perfect density and a known slot, the 96 B joined ideal
costs only 7,790,853,604. These grants ignore locating by name and
ordinal simultaneously. The split isn't universally cheaper.

## The other direction is not free

For a retry add a degraded membership probe and up to two degraded
capsule sectors (allow straddles). For a separate ordinal request
charge the two capsule sectors and, at 88 B, the back-link membership
probe. These are exploratory **additional** requests, not another bill
for the already included subscriber. At 2 PB and 88 B:

* With 1,801 extra requests/s **each way**, the best one-exposed
  layout changes from ten to six spokes on capsules, costing
  7,902,451,514 B/s. With 18,010/s each way separate triangles cost
  7,972,600,994. No result on correlated sequential replay follows.
* Spending the entire margin on one extra duty allows 53,857 worst
  straddling retries/s **or** 53,857 such reverse requests/s **or**
  120,728 extra exposed membership probes/s. The next integer fails
  in each case. At the minimum-rate placement the unspent margin
  alone permits 1,274,053 B per search for 100 searches/s.
* One 32 B seal per data sector would take **25,190,466,933,344 B**
  unprotected, far beyond 2,048 GB resident. Giving a dense seal
  plane the membership code, charging retention and growth but not
  any lookup or path, raises the bill to 7,921,132,216 B/s. With
  the other extras removed the shared tariff alone allows at most
  78,828,419,467,028 B of extra stock at the tape's code, **not**
  including construction, writes or a new link check. None of these
  margins can be spent twice.

## What if an update still needs all the old members of its region?

Allow `H=T/7` names still hot and publish only `T−H` new capsules.
Remove the entire fresh-probe charge so any membership reads reused
by the builder count only once. At each layout add the **larger** of
the dense protected membership outputs for `T−H` names and the joint
input/output floor from [Toll](toll.md). No double charge. Keep
replacement and audit distinct, as in the control. Below, the fixed
trace uses one eligible region per arrival. The feedback bound applies
to one or two under the stated offer and region-size assumptions.

| 2 PB | Fixed trace B/s | Feedback B/s | First excluded old fraction, ppm (one / two) |
|---:|---:|---:|---:|
| 104 | 8,110,540,298 | 8,234,065,844 | 209,164 / 394,905 |
| 96 | 8,058,981,136 | 8,182,506,682 | 268,600 / 513,778 |
| 88 | 8,007,421,975 | 8,130,947,521 | 328,036 / 632,651 |
| 80 | 7,955,862,813 | 8,079,388,359 | 387,473 / 751,524 |

These are exclusions by a **sufficient lower bound**, not achievable
fractions below the threshold. For 88 B and one choice, 328,035 ppm
costs at least 7,999,999,176 B/s; 328,036 gives 8,000,000,043.
At full input even removing the clock leaves 8,013,780,316 under
feedback. Conversely, crediting one entire dense membership pass
against the full-input charge drops that 88 B screen to 7,986,369,466
with the clock. This is a sensitivity, not evidence of such reuse.
At 10 PB the full 88 B feedback screen is 26,844,295,996 B/s;
the larger proportional cap cannot pay a shortfall at 2 PB.

**Keep the reversible representation as a control.** To change the
decision, bound the changed input itself under continuing skew. Account
for upper paths, seals, both query directions, growth beyond the
region and slot widths, split and handoff traffic, old readers, failed
changes, erasure, search and durable service together. Neither a cheaper
answer nor a fit for reading a static directory pays for maintaining it.
