# Dogleg pairs: GF(4) incidence and literal role-byte reconstruction

Companion to the [dogleg protocol](dogleg-protocol.md). Source:
[`pairs.rs`](../../crates/reference/tests/dogleg/pairs.rs),
[`bytes.rs`](../../crates/reference/tests/dogleg/pairs/bytes.rs) and
[`negative.rs`](../../crates/reference/tests/dogleg/pairs/negative.rs).

## Geometry and stripes

The 16 sites use the Folio GF(4) affine plane: five parallel directions,
four lines per direction, four sites per line, 120 unordered failure
pairs (24 per direction), and a complete neighbor partition. Check all
120 global failures for each direction, line and parity site: 80
matched configurations.

Each matched configuration has one parent stripe and eight child stripes
on the same four sites. A stripe stores three independent deterministic
512 B source sectors, each on both endpoints of one edge of the three
data sites: six direct data copies plus the XOR parity on the fourth
site, for seven stored sectors (3,584 B). Both layouts use **the same
source bytes**. The offset layout advances the edge of each of the three
child symbols by one, at every child label. No site or line changes.
Across the four parity positions each site stores 63 sectors (32,256 B);
every site is parity five times across the 80 configurations. Storage is the
same for every aligned and offset case: 27 source sectors (13,824 B) and
63 stored sectors (32,256 B) per line rotation.

## Access and byte checks

For each configuration, failure pair, three parent/child sector choices,
eight child labels and aligned/offset placement (460,800 cases), both
parent and child sectors are reconstructed only from surviving stored
role bytes, never from source originals. Losing both copies of a symbol
rebuilds it from the other two direct symbols and parity (3 sectors);
otherwise one surviving direct copy is read (1 sector). Aligned child
direct pairs equal the parent pair; offset pairs share exactly one
endpoint. Both full 512 B outputs are compared with independent source
reference bytes (921,600 checks; 7,680 reconstructed target accesses).
Worst parent-plus-child cost is 6 sectors aligned and 4 sectors offset
when an accessed direct pair is hit, and 2 sectors for both otherwise.
Total sectors over all failure pairs match at 468,480 for each layout.
Across all 31 nonempty direction masks the maximum costs for each
of the 120 pairs reduce to five classes. All 155 aligned/offset
class-price pairs agree with the [independent ledger](dogleg.md).

An additional 12,096 actual map queries on three directories use
the same two placements and all six two-site failures on a single
line. Each verified parent selects the actual child, including on
misses. These checks also reach maxima of six and four sectors.

## Negative controls and limits

Eight changed-evidence and eight missing-evidence cases (reconstructed and
direct access, parent and child) fail closed: changed bytes are refused by
both the trusted full-byte reference and a SHA-256 parent seal over parent
and child bytes; missing bytes are unavailable. Neither can certify a
negative. Reconstruction has no source/reference parameter and no lookup
oracle; references and seals are consulted only after reading stored roles.

These are static counts on synthetic sectors, not billing, directory size,
hardware timing, qualification or deployment evidence. No corruption,
omission or loss outside the enumerated model is covered.
