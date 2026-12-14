# Select 024 — price of knowing where to look

Freeze before coding. Reuse [Edge's depth-six](edge-canopy.md)
5,120 B slot, [prior charges](edge-cost.md), full State calendar
IDs, raw stars, 512 B and 4,096 B allocation, one sealing pass
and full rewrite, additive and replacement scenarios, both
helper prices and 2 and 10 PB. Check the binding 2 PB raw case 190
first. Its full shared room with the root resident is 55,266,433
B/s. The original data rate is 200,000,000 useful B/s. An extra
guarded 4 KiB index fetch costs 507,031,250 B/s at sector allocation.

## Scope and declared wire prices

Use 16 logical keys per group, 36 historical versions per key,
576 versions or 57,600,000 logical B per run. Use the all-large
sensitivity for resident memory. **Do not** count an inherited
version as new input. In the actual calendar charge only the
original `m` bulk obligations per frame. Preserve the earlier
day of hot bodies, data-root entry, 64 B per-version authority
overhead and all extra proof, scratch, replacement, renewal and
installation charges. The descriptor has to fit the original
record budget; no extra independent read to obtain it.

Assume sorted run key ranges, an explicit resident fence directory
and authenticated current grant. Per run pay **128 B** for key
bounds, epoch, branch mask, temporal root, layout generation and
current grant. The data root is already in Edge. Add a 32 B
authenticated digest for each auxiliary 4 KiB page, including
the feed, and a 16 B pointer and length per key unless the entire
run qualifies for Formula. None of these are a cache hit by fiat:
report full resident memory and a further cold access for a missing
fence. Daily retention of previous generations is not permission
to use an expired grant.

* Flat stores a 32 B header plus 36 independent 48 B entries per
  key. Switch and Log pay 32 B per key including the four ordinal
  addresses and offsets, plus 16 B per constant switching segment
  for each branch. Pack whole key entries in key order without
  crossing a 4 KiB page. Pay tail waste, all gaps, proof bytes,
  and physical guarded allocation per page. In every layout add
  the complete ordered replay map of 576 × 32 B rounded to whole
  pages. The Log can regenerate summaries from it; do not waive
  that indexing cost. Formula cannot omit the replay map.
* Formula is only eligible when all 16 keys use the exact Clock
  time, physical and dense-key rules. Otherwise show it **blocked**,
  plus the independently verified Switch fallback. Do not present
  extrapolation of a clock as time selection. Measure the real
  encoded bytes, not process RSS or ratio to a JSON fixture.
* A state-at probe uses one data record even for an empty answer
  in the capacity stress. For the auxiliary memory price use a
  binary search at the run fence (one 16 B comparison per level,
  `ceil(log₂(runs))+1` levels), 128 B gate and 32 B digest, plus
  16 B for the pointer, a 32 B key header, and the largest binary
  search in any branch of the corresponding run. Compare entries
  at 16 B for Switch/Log; Flat gets sorted lookup with a 48 B
  directory entry and at most six comparisons, as a favorable
  lower-work control even for bitemporal resolution. Also price
  reading the **entire** key record; do not confuse the lower
  estimate with what was implemented. Formula has no per-key
  fetch. A cold auxiliary hit reads one extra guarded record;
  separately stress a missing fence, full-history selector needing
  the other data record, and the replay origin needing a feed page.
  Show the actual fraction of positive, deleted and absent queries
  separately; no saved data credit for an absent point.

## Resource tests

First reconstruct the old price at the same physical inputs,
including the exact prior masks and case 190 hit and miss. Add
`ceil(m·(resident_header + ceil(allocated_index_bytes·4096/4160))/576)`
to the earlier cold frame and reprice retention, audits and
replacement through the same Array8 equations. Reuse no audit
credit. Charge an extra 32 B of temporal evidence per admitted
bulk version at issuer and both live owners (two writes, three
reads), throughout the hot day, audit and repair. Model a current
policy refresh with both owner writes, a verification read and
one full fence refresh per 30 days. Charge build of all extra
metadata at `100m/576` runs/s (once) or `100m` runs/s (rewrite
stress); read the full feed and write both temporary copies.
The old body verification still runs. Include 352 B of local
table processing per data read as memory traffic, even on hits.
Bill these memory bytes against the shared and busiest source
limits as a sensitivity. Charge extra physical reads evenly
across six helpers. Include the corresponding source, ingress,
target, link and combined pool limits, not just total storage.

Compute the maximum extra miss rate in integer millionths and
test both sides of each boundary. Compare independent uniform
key probes under 8, 32, 128, 512 and 2,048 decimal GB of resident
space including roots and fences. Give perfect replacement its
best whole-page selection (most keys per packet first) for each
layout. Never pick a different cached set for each request.
Separately report an all-resident map and all-cold lookups, and
the adversarial case where every request misses a non-full cache.
Join only matching cases to the previous Shift timing, carry
Fresh and the client limits, and compare best fixed with a free
per-case chooser. A grant service, rank search, or fleet distribution
not established by the experiment is not a measured success.
