# Splice 022 diagnostic — can a field boundary beat a page?

Freeze after the [main experiment](splice-protocol.md) measured zero
Scatter fits among 124, before testing alternative partitions. Model
`8d78f3797d39f25af17908f42566f746270b030e24577fd5c04d201ed3c076ef`,
chronology `480432229b5598e6957516f67b408ad2e85b86955f64e2a9f206fda866c9154c`,
calendar sweep `5140f74e90bd40ea3a10cc28cbbeec2e29e1605333aebd90d26526e66d8d5ab9`.
This is a structural sensitivity test, not a second CPU trial.

The eight overwrites hit a **common column**, 17, in eight equal
12,500-byte records. First give the existing control free choice of
every supported uniform width (2 through 100,000), and the option
to reseal a whole open leaf rather than splitting it around an edit.
Retain the exact proof and cost rules, including the binding, both
old and new folds, a one-byte literal per record, no useful third
vote and no free knowledge of the new value. Reject page tuning if
even that oracle misses.

Now suppose the format itself identifies a short field, not the
future edit. Protect one common ordered binary partition per record
**before** learning the column. Compare a 64-byte header plus tail,
a whole record, and the best fixed tree up to depth 16. One leaf
changes per record. Carry its exact prior bytes plus a 4-byte length
and one opaque 48-byte sibling per level; rebuild the old root before
trusting the result. Reseal that leaf in place in a new version.
Preserve the prior version. Serialize the hashes at each site.
Test 0, 250, 1,000 and 5,000 ns propagation. Give the Log the same
structure. Count the extra nodes and the earlier protected directory.

For `n` rows and local depth `d`, a leaf of `b` bytes costs
`n(b + 4 + 48d)` proof bytes, `2n` leaf hashes of `b` bytes and
`2(n(d+1)−1)` merges, plus the same command, binding and flight.
At zero delay this gives `4,804 + 2,432d + 8b + 16ceil(b/2)` ns
for this table. Every leaf must satisfy its own ceiling to give a
universal answer. One short, well-placed header might pass; a deep
tree pays for the other branches even on a tiny update.

Maximize the **number of columns** that can meet the same deadline
under one partition. Account for an uncovered tail even when it
contains no successful edit. Provide a realizable ordered tree,
compare tiny instances with exhaustive enumeration and check actual
byte updates at every leaf edge plus columns 17, 64, 6,249 and 12,482.
Test corrupt siblings and changed old bytes. Measure how many fixed
trees a perfect advance selector would need at a minimum to cover
all columns; the selector cannot materialize the trees for free.
Do not infer an owner distribution, train on generated columns,
or remove scatter costs from the main result.
