# Apron: can one boundary record pay for its own movement?

**Keep the equality shortcut. Do not make every promoted position
resident or depend on a private write per touched leaf.** At 2 PB,
allowing a later position read leaves 30 choices within the exposed
data price. Returning the position directly from the directory leaves
none. Even with free movement inputs, direct reads and the best stock
and growth prices, assigning one separate 512 B transfer per touched
leaf per batch costs at least **8,072,926,119 B/s**, above 8 GB/s.
This is a transfer assumption, not a claim about a device minimum.

[Plan](apron-protocol.md) · [Charge code](../../crates/goals/tests/apron/bill.rs) ·
[AWS and local profiles](apron-tiers.md) · [Replay](tenon-replay.md)

## One fixed design must cover the inputs

Start with [Fret](fret.md)'s 23,790 geometries per checkpoint:
0–64 public high bits `h`, 4–64 members `b` per leaf, movement
radius `d=1…6` and two scopes. Try 48- and 64-bit positions `o`.
Use the largest tested burst stock `L`, not the unrelated no-week
ceiling. Apply [Lintel](lintel.md)'s memory test separately on all
the same populations. Require one geometry to accept all of them;
never add costs of unrelated worst cases. The shuffles only change
old assignments, not the fresh burst.

Preserve [Notch](notch.md)'s 96 B ordered answers, all hot work,
100 MB/s useful ingest, 200,000 successful historical points/s,
clock read and audit, 3×64 MB/s ranges, movement, 20% reserve, one
missing home and two cold sites unavailable, monthly audit, weekly
replacement and checked output. Use `T=108,924,480,000` fresh
decisions and `H=15,560,640,000` pending for archiving. The primary
test drains the full week. Keeping a final hot day is a separate
concession. No archival queue relaxes pre-ACK protection.

Grant free lookup of the pivot on every fresh negative. Test exactly
one full name scan of the target leaf's other `b−1` members. Round
**downstream duties separately** to 8 B lines, but grant arbitrary
bit packing and free alignment within those limits. Let `s=128−h`,
`P` the [certified publication floor](rake.md), and `ceil8(x)` mean
`8 ceil(x/64)` bytes for `x` bits.

```
old membership bytes     L · ceil8(b(s+o))
scan bytes per check     ceil8((b−1)s)
changed records          (d+1)T + dP
isolated change bytes    ceil8(s+o) per changed record per duty
```

A partial final round's residual changes still count. Give its
additional publication charge away. The model pays seven isolated
transfers where indicated: two copies and parity, readback of all
three and one old parity input. Give away discovering and reading
the old displaced members. The directory and residuals may not
actually attain all these favorable roundings together. [Tenon](tenon.md)
measures the difference between changed fields and complete files.

## Price comparisons

For the **direct** screen keep the best fixed point mask. Grant
unamplified fresh reads and independently cheapest compatible old
and new protection for retained and appended bytes, as in
[Ballast](ballast.md). For **exposed** access select one of
`31 × 44 × 44` fixed point/index/outcome placements before taking
the worst of five losses. The earlier [Thimble](thimble.md)
coefficient reduction is exact here when the outcome log is not
queried. Recheck all placements for the profile controls and hits.
No charge yet for authority state beyond the necessary routing
test, search, failures during a switch, seals, spill or proof work.

| 2 PB minimum B/s | Resident position | Position fetched on hit |
|---|---:|---:|
| Publish every change immediately, direct | 8,049,076,579 | 8,026,032,066 |
| Batches, direct | 7,994,596,715 | 7,973,530,150 |
| Batches, direct, old parity read waived | 7,980,767,553 | 7,959,418,424 |
| Batches, exposed | 8,011,083,100 | 7,990,016,927 |
| Batches, direct, 64-bit positions only | 8,012,291,936 | 7,990,234,245 |
| Duplicate key, direct, free extra stock | 7,994,026,270 | 7,972,300,389 |
| Duplicate key, direct, pay extra stock | 7,997,565,314 | 7,977,072,987 |
| One 512 B block per touched leaf per batch | 8,072,926,119 | 8,072,926,119 |
| One 4 KiB block per touched leaf per batch | 8,645,213,220 | 8,645,213,220 |

The duplicate control stores all `b` members below the directory.
Scan `ceil8(bs)` and charge only `ceil8(s)` on a cut change, plus
the same residual changes as promotion. Compare both no duplicate
stock fee and one such cut per leaf. The right column gives that
control the less restrictive cut-only RAM test as well. An
on-demand position is free on a miss, **not** on a boundary hit.
The block rows replace the isolated-change fee, not the entire
service. They even grant one block when a leaf would need several.

### Where the choice reverses

* Resident: 25,798 geometry/width choices remain after routing. At
  most 16 survive the direct data screen. The best has `h=30,b=39,d=2`,
  48-bit positions, a 472 B scan, 97,459,302,255,728 B membership
  stock and 348,494,890,848 mandatory record changes. The direct
  price with a constructive staggered schedule is 7,995,511,941 B/s,
  still without discovery and proofs. A literal six-byte position
  field in RAM instead of a joint information lower bound puts the
  lowest direct price at 8,007,661,319. No exposed case fits.
* At that geometry, a uniform changed unit at the same count can
  cost 25 B, not 26. A private block charged **once per touched leaf
  per batch** could cost 271 B, not 272 (7,999,988,988 vs
  8,000,366,097 B/s). These are different tariffs, not additive
  allowances. The optimistic publication ceiling is 20,586,639,029
  at 24 B per changed member per duty.
* Delayed position: 31,154 choices, 243 direct and 30 exposed
  survivors. The lowest exposed charge has `h=31,b=29,d=2`. With
  a separate positional fetch a hit can lose all that margin. At
  10 PB none of this grid passes the cut-only memory test. Report
  rates for named geometries there as sensitivities, not winners.

**What might change this?** At 2 PB, granting just one 512 B
transfer per *path publication* rather than per touched leaf gives
7,923,970,573 B/s at the best resident geometry for that grant.
Granting fully pooled protection for the logical change bytes
instead gives 7,929,831,342. Neither supplies an index that can find
the changes, prove a miss and retire them. Stop tuning individual
leaf writes. Any pooling mechanism must pay for its active lookup
path and repeated replacement on the [actual target profiles](apron-tiers.md).
