# Rake: price each waiting boundary, not just their sum

Labs `aac957d4`, 2026-12-31. Use [Pitch](pitch.md)'s rightward
paths. A fresh member is between the target's two smallest old IDs.
New minima in the subsequent leaves displace old minima back into
their residuals. For a publication admitting `k` new members on a
path, test whether `(d+1)k+d` changed [promoted](tenon-protocol.md)
records are unavoidable and attainable, even with free reordering
inside unordered slots. Count only actual records that change; no
claim that each needs a separate transfer under grouping.

* Cycle through `M` disjoint paths for `v=b−1` complete rounds.
  Use all 1,801 positions per frame, 1,351 and 450 in two scopes.
  For incomplete rounds retain a common whole number of frames per
  round, granting unmatched arrivals free deferral or service.
  Full week `T=108,924,480,000`, backlog `H=T/7` after each arrival,
  require drain. For the primary case `v=28` keep all arrivals.
* Grant even arbitrary batching with hindsight. Use [Shoal](shoal.md)
  as a control. Price the front at each round boundary by a nonnegative
  integer. Minimize the count plus weighted wait for one path by
  independent partition DP. Prove any certificate, allowing arbitrary
  partitions, concurrent flushes and early preparation. Aim for a
  stronger constraint than area. Verify integer rounding; keep a
  constructive upper control. Compare a final hot day separately.
* Test small exact schedules independently, including all post-arrival
  buffer constraints, partial schedules and finite counterexamples
  to tightness. Include byte/slot-level promotion, demotion and new
  leaf controls. Show where combining changes can win or lose against
  the duplicate-minimum control. Keep weekly consequences separate
  from unlimited steady-state claims.

Prediction: paying the minimum once per path is too cheap even at
perfect forecast. Stop selector tuning on an optimistic exclusion.
Emit `QOREDB_RAKE`, `schema`, `protocol_sha256`, `synthetic:true`,
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized` false. Match compact bytes in both profiles.
