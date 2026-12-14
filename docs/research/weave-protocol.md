# Weave 025 — does routing to one band survive overlapping runs?

Freeze before implementation. [Grid](weave-plan.json) ·
[price contract](weave-cost.md) · [predecessor](select-024.md).
Generated one-tenant model and physical falsifier, not qualification.

## Admission and stopping rule

The previous whole four-byte time vector left 274,100 B/s at the
binding price: 1,120 B lookup, at most 1,125 B with the same other
work. Another 16 B comparison costs 781,250 B/s. **Replace** the
per-run lookup; do not append another index to it. For R runs per
group, a group-fence search might save 16 log₂R B. Even so, eight
runs can expose 81 event clocks or 324 B before metadata, versus
about 213 B available after gate, local table, digest and key pointer.
An epoch-by-epoch resident scan cannot be the only control.

Compare a complete ordered log with a verified multiversion point
index to a protected representation of just the address changes.
The control gets the same local data proofs and can use the very
same address changes. Both retain ordered replay. Test two different
claims: fewer routing coordinates, and less traffic for a *request*.
The first need not imply the second. Charge the need to find old
successors, prove absence and replace a directory still in service.
Keep every branch private at the API; no client gets another path's
records or an unfiltered page. No cross-organization pooling.

Reject any wrong version, fabricated absence, partial transaction,
stale release, unverifiable replacement or hidden data origin.
Reject a universal budget claim at the first necessary miss, even
with a free chooser. Do not train on synthetic shapes or optimize
another codec without a credible joint operating point. Keep the
other [obligations](../contract.md) and previous hot and failure
screens unchanged.

## Prediction to try to break

For one key on one path, retain a subset of original events.
On cut c and inclusive effective bound t, take the lexicographic
maximum `(event, recorded)` among retained points with recorded
position ≤ c and event ≤ t. Require the exact **band**, including
explicit absence without a data access. Use the complete local
descriptors to resolve the actual slot. This class cannot invent
coordinates, route by a learned guess or change the bands.

At an append, compare the old and new band at its event time.
If different, mark that event. Restore the old band at the least
**strictly greater** event time if needed, even if it calls for a
previously unmarked old coordinate. Predict at most two new marks
and no lost old cut; prove or refute minimum count in this class,
including ties. Track actual retroactive marks, not just changes
of the current version. Contrast with adding marks only for new
positions. Compare with all subsets on tiny inputs and an independent
per-threshold construction. Bound storage and single-request work
separately as history grows. No general lower bound on other indexes.

## Workload

Group R consecutive runs of 16 keys and four bands of nine versions
per key. All 16 keys mutate atomically per position. Feed order is
`(run, band, slot)` starting at zero. Run zero band zero is common;
each branch b sees it then band b in each run, skipping a duplicate
of the common band for b=0. Thus branch 0 grows to 9R positions,
branches 1–3 to 9(R+1). Local positions on siblings are **not**
interchangeable. Each new run extends all four paths, rather than
increasing only the number of unrelated keys. Each archived payload
is counted once. All layouts share the same payload and identities.

Use key index k=0…15 and branch b=0…3 (b=0 on the common prefix).
Local path position p is one-based, j = (p−1) mod 9, i = (p−1) div 9.
Use these nonnegative clocks times 1,000,003, stored as u32:

* Forward: `3p`.
* Weave: `256j+i` (interleaved sorted order, fixed across extensions).
* Corrections: `(149p+53k+29b) mod 997`; for k=0 use `500+p`
  through 18, then `2+b` at 19. Use this override on the relevant
  path; branch zero reaches 19 in run three. On branch 1 delete
  at 20 and restore at 21. Retain both, never fall back to an older
  live winner. Branches 2 and 3 are not deleted.
* Ties: `5·((p+2k+b) mod 5)`. Later recorded wins.

Replay material is authoritative under a selected commitment.
Rebuild and verify all layout bytes before activation. Persist
both actual runs using the depth-six One projection from 024,
with explicit run-local descriptor coordinates and separate immutable
version IDs. Validate every physical record against the feed.
Require every cut 0 through the path length, every distinct bound,
gap neighbors and signed extremes on the physical two-run test,
against an independent scan. Exercise both cold and preloaded
directories. Resolve one 4 KiB page per live result and verify its
actual bytes. Count data, directory, replay and resident work.
Test common and divergent cuts, a correction across runs, bounded
history or changes, equal sibling offsets, purge, withdrawal before
release, stale generation, omission, intact wrong run and a
validly rehashed wrong routing map. Retain generation one while two
is being installed. Reopen after actual interruption and reject
a complete but unselected generation. No new media durability claim.

## Layouts and depth study

One authenticated 16 B pointer per key/path, including path length,
offset, codec and key. Choose the group by a nonoverlapping key fence;
the same key can occur in every run **inside** it. Run and band
follow from the path position and verified geometry. Group sorts
and control overhead are charged. Pack whole entries in key then
branch order into 4 KiB pages. Do not split entries ≤ one page.
Start larger entries aligned, permit continuation, and pad the file.

* Ticks: all clocks in chronological order on this path, 4 B each.
* Marks: one 2 B slot mask per band plus 4 B per retained clock.
* Order: all events sorted by (clock, position), implicit balanced
  binary tree. One node per event, 8 B: clock, u16 path position and
  u16 minimum recorded position of its subtree. Seek rightmost
  eligible, skipping whole subtrees whose minimum exceeds the cut.
* Pruned: identical ordered index over the minimum routing subset.

Price the whole linear entries and actual worst distinct tree nodes
read. Count page addresses touched, including failed descent. Check
tree searches over every cut and effective cell, or prove a matching
maximum via an independent bound. Report data-independent upper
bounds separately. Enumerate all R in the grid. Finite u16/u32
fields and the fixed fork geometry **are not** an indefinite format.
