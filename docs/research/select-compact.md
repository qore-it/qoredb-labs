# Select 024 diagnostic — is choosing the band actually cheaper?

Freeze **after** the [primary experiment](select-protocol.md),
before testing other representations. Inputs are the original
physical `122b8018441d54b4e7114b8555f883fe504edd661e4785a519e877e3d626ede7`,
prices `5056f72d807506acee20aa3acb8f8af244b82f4790de22dbd2c102e6d1c8d8d8`
and switches `cd99c47f399a5fe6cb7633c329ca2052f49653cf9561cdde41ed5d6c7b423c6b`.
Corrections required **587** switching segments across 48 branch
directories, no identical complete directories. The largest whole
entry lost 24,034,655 B/s in case 190. Even the favorable binary
search needed at least 447,398,555,968 resident B, against the 128
GB sensitivity. Minimum **segments** does not mean minimum bytes.

Change what the index represents: give the control the same local
time descriptors, dense per-band recorded positions, authenticated
page and branch map. Do not need a copy of every identity to compute
the time-qualified **slot** in advance. Compare on actual Log data:

- **Ticks:** 16 B header (key, four physical ordinals, timestamp
  origin); store 36 event deltas in recorded order. Inspect just
  the inherited and one visible tail when selecting a point. Select
  by maximum eligible event then recorded position. Check the full
  identity and metadata in the authenticated winning record.
- **Steps:** identical header plus three branch counts and one
  byte reserved for format, then each segment's time delta and
  one-byte threshold. The first timestamp of each branch is
  implicit negative infinity; omit its delta. Read the requested
  branch sequentially, not a free predictor. Use the same external
  per-key pointer charge for both.

Use widths **1, 2, 4 and 8** B per unsigned delta. First run all
six original histories at their true one-byte width. At the other
widths, transform nonnegative effective clocks monotonically by
`t → t·2^s + t²` with `s=9,24,55` respectively. This preserves
order and ties but not actual durations. Do not divide the values
back or assume any such transform on read. Use actual regenerated
records with new temporal commitments, independent event queries
at every boundary, in the gaps and at signed extremes. Compare
both hot and cold routes with the direct history and original byte
identity, check ties, tombstones and private cuts. Recheck the
entire compact mapping against its admitted replay before use.
Reject a self-consistent rehashed wrong threshold under the old
pin. No training on these clocks.

Keep the [original ledger](select-cost.md), but permit compact
resident bytes from authenticated packed key entries rather than
charging resident zeros for tail padding. Pay the **same** rounded
cold index and decode every page before admission. Price each
entry with the largest allowed branch and separately the whole key.
Charge 16 B for the pointer as before, 352 B even on a negative
and 32 B digest plus unchanged run traversal and grant prices.
Give optimal uniform caching the smallest entries first for each
budget; assume integer numbers of complete entries. Carry all
miss, adversarial, detachment limitations and clocks unchanged.
Compare always-Ticks, always-Steps, a causal smallest-encoded-run
rule, then an oracle allowed to choose per scenario. Stop if
cheaper selection still cannot meet the binding price. Separate
the storage needed from the logical work needed on each access.
