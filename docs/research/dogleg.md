# Dogleg: pay for two reads without losing both direct copies twice

**Two dependent reads can fit where two independent worst cases do
not.** With an 88 B ordered answer, reading a directory and one child
under two cold losses needs **7,985,866,195 B/s** in the 2 PB model.
This includes dense first writes for both, but not the cost of keeping
them current. With dispersed arrivals, even **free reads** do not pay
for replacing one directory and child sector per changed region.

[Protocol](dogleg-protocol.md) · [Reconstruction](dogleg-pairs.md) ·
[Actual route](../../crates/reference/tests/dogleg/page.rs) ·
[Price](../../crates/goals/tests/dogleg/bill.rs) · [Replay](bobbin-replay.md)

## One region

Use one 512 B directory with a 16 B header (format, region, child
count and map length), a [Shoal](shoal.md) three-cell map and a 40 B
address/seal per child. A child has 21 full name/ordinal entries. For
`k` full children the map has `3 max(8, ceil(7·21k/15))` cells of
`ceil(log₂ k)` bits and a 20 B header. Eight children use 109 B of
map and 445 B total. Nine require **530 B**. Across fanouts 1–8,
756 hits and 756 misses resolved through one verified parent and
one child. Twenty-four missing/damaged inputs refused. This assumes
admission already checked every member; it does not turn an arbitrary
builder's digest into coverage.

Grant a direct, trusted parent address and seal. One digest per
parent costs **683,131,306,688 B** at 2 PB and **3,427,512,259,072 B**
at 10 PB. Four resident copies already exceed the 2,048 GB pool at
2 PB. Neither locating nor replacing these upper anchors is paid
below. At full occupancy the two checkpoints need 21,347,853,334
and 107,109,758,096 parents. Even dense numbering needs 35 and 37
bits respectively, plus eight for a local slot. That can fit in
eight bytes but **not** [Bobbin's](bobbin.md) fixed u32/u32 split.
A changed handle format, checked translation and cutover would be
required. Never reinterpret an existing slot on overflow.

## One loss, two linked probes

Place three directories on the three edges of one triangle, with
parity at the fourth site. Do the same separately for each of their
eight child labels. Either use the parent's edge or rotate it by
one **inside the same triangle**. This is not a rotation of the
loss classes. Losing both endpoints of a symbol changes its read
cost from one to three. Two distinct edges cannot both be lost to
one pair. Thus the two reads cost at most four rather than six on
an exposed line, two otherwise. The balanced aggregate over all
loss pairs is unchanged. The difference is the maximum that an
adversarial query stream can target.

Keep [Recompose's](recompose.md) full joint clock and recovery price.
In the independent control choose a point mask and independent
directory, child and capsule placements: `31 × 44³ = 2,640,704`
choices per size and width. Sum the two probe exposures in each
loss class, allowing disjoint classes. In the aligned and rotated
arms use the same triangle mask on both levels: `31² × 44 = 42,284`
choices each. Take each placement's worst class before minimizing.
Pay the installed parent and leaf sectors, dense weekly growth with
readback, repair and audit. Round the last partial sector, but grant
balanced rotations without additional stripe padding. No address
choice after observing the failed sites.

| PB | Capsule B | Aligned B/s | Independent B/s | Rotated B/s |
|---:|---:|---:|---:|---:|
| 2 | 104 | 8,216,789,250 | 8,103,934,579 | 8,090,713,478 |
| 2 | 88 | 8,111,941,967 | 7,999,087,296 | 7,985,866,195 |
| 10 | 104 | 27,309,751,069 | 27,309,751,069 | 27,309,751,069 |
| 10 | 88 | 26,832,340,076 | 26,832,340,076 | 26,832,340,076 |

The strongest independent 2 PB control puts points on three
directions and separates the two route levels onto the other two.
That also fits at 88 B, by only **912,704 B/s**. Rotation restores
four point directions, both levels on the fifth and ten spokes
on outcomes, leaving **14,133,805 B/s**. In isolation that funds
1,788,809,718 additional checked parent/child pairs per week,
versus 115,514,162 with independent placement. Both next counts
exceed the cap. Neither headroom figure pays for extra hits, map
construction, search, anchor renewal or continuous replay.

## What stops the design

For an independent update screen, grant zero charge for all probes,
old input, additional proof and spill. Allow the last hot day on
both planes. Require just one new checked parent sector and one
child sector per region publication. There are more initially
occupied regions than pending names. Given enough distinct unused
IDs per region, always offer a name whose fixed region has no pending
member. By [Thinnest](thinnest.md), no two pending members of the
same region can meet. Grant even unlimited extension inside each
original owner without split charge; do not pool new writes across
owners. The planner must pay for **93,363,840,000** pairs. This
replaces, not supplements, the dense directory and child outputs.

At 2 PB even optimizing independently over the full placement menu
gives **8,409,382,384 B/s** at 88 B; the most affordable pairs number
35,000,381,719. Groups of at least three would be needed on average
rounded up. At 104 B the price is 8,512,500,706. The 10 PB proportional
service doesn't exclude these rates but already lacks RAM for even
the one-copy parent seals. This does not exclude sharing output
across owners, sub-sector updates or a different projection.

Keep the linked placement control. Don't tune another same-owner
flush or trade away complete negatives. This is a synthetic geometry,
codec and conditional service comparison, not one integrated cluster,
an independent-site inventory, protected ACK, latency result or release.
