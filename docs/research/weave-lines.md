# Weave 025 — can a better placement remove the line penalty?

Diagnostic frozen **after** the [primary pricing](weave-cost.md),
before tracing the line sets. Inputs are `price.out`
`ad6b11949ca6e0bb3d8acf957117b0a98bb032c3d1c329b66931e2e1b8639f54`
and `joint.out`
`dd353d533522bc7b703e4fd7bf9819f1070aa9417ecca6fef46e32554cdf2143`.
On Corrections at 128 runs, Order with all prefix builds and the
penultimate directory retained fits 48 calendars at 8 B per node,
44 at 64 B. The binding case allows **257 B**, four whole lines,
for this path instead of 31 separate line transfers. A contiguous
index need not pay once per node. Do not infer a miss from that
stress alone.

Hold the measured ordered search algorithm fixed. A necessary
test of **any one placement** assigning each eight-byte node to
one nonstraddling 64 B line, no replication: two legal searches
touching node sets A and B must have at least
`ceil(|A ∩ B| / 8)` lines in common. Together they need at least
`ceil(|A ∪ B| / 8)` lines. A per-request cap L therefore requires

`2L ≥ ceil(|A ∪ B| / 8) + ceil(|A ∩ B| / 8)`.

Use requests on the **same actual path**. Also test each request
alone. Return actual cuts, bounds and node ordinals for each decisive
pair and independently verify both search traces. Include the
implemented contiguous placement with perfect reuse inside one
request and no credit between requests. A feasible pair test is
not a feasible layout. A refutation does not rule out replication,
different search algorithms, cheaper memory, cache reuse between
queries or a different service split.

Compare Order and Pruned for every shape at R=2, 8, 32, 64 and
128. Fix the primary 2 PB quarter-helper sector price, replacement,
online, no per-version body rewrite and resident map. Invert
case 190's pool and source limits with exact rounding. Test the
actual path witnessing worst node count at that shape and depth.
Sweep every cut and cell on that path; deduplicate sets and keep
up to the largest 2,048 distinct sets, breaking ties lexicographically.
Pair only these sets. Repeat after optimistically giving the
highest one, two and three tree levels away without traffic,
not removing them from retained space. Preserve the previous
charges for the gate, fence search, key, digest and local table.
Stop simple rearrangement where even the pair bound misses.
Results are conditional cold-line working sets, not a prediction
of cache misses or measured CPU performance.
