# Clamp: force address and movement costs in the same input

Labs `36c60c4e`, 2026-12-30. The first [Thimble](thimble-protocol.md)
screen at 2 PB leaves a gap: 8 B transfers give 7,964,656,656 B/s
at four slots but 8,019,971,348 B/s for the best width not already
excluded by the separate [Cleft](cleft-protocol.md) count. That
comparison uses different histories. Do not add them. Test a
stronger joint witness now that [Pitch](pitch-protocol.md) supplies
reachable layouts and exact movement positions.

* Retain both scopes and the original old and fresh order. For each
  original full seed leaf except the last, put its maximum and the
  following leaf's minimum on **consecutive** opaque values. Vary
  each pair independently inside disjoint ranges. Keep the fresh
  insertion gaps, names and schedule fixed. Prove that one monotone
  advice string selecting one logical leaf per hit cannot serve
  two different inputs. Contrast exact-current-minimum routing.
  Check small actual ranks and query routes, including a case where
  the separation condition is relaxed. No count against a new order,
  adaptive read, selective cache, arbitrary nonmonotone map or
  another placement rule.
* Use `b=4..32,d=1..6`, also test whether bounds extend beyond
  that grid. Use the 2/10 PB populations, every fixed protection
  duty, hot work, clock, reserve and readback as in Thimble.
  Allow independently cheapest stock and tape growth. Charge just
  one direct 16 B name lane per occupied target slot per fresh miss,
  and 24 B per changed cell per duty without alignment, directory
  renewal, old movement inputs or hit fees. Compare six writes and
  checks to those plus one old parity read; vary drain versus
  one final hot day. Show the nearest affordable dimensions and
  explicit room for a different transfer. Distinguish this tariff
  from the cheaper bulk and reuse sensitivities. Verify inputs against
  the existing models; keep claims conditional on the action set.

Prediction: for the drain and isolated update rule, no tested size
handles both obligations. Stop on a counterexample, uncovered hit or
an unfunded duty. Emit `QOREDB_CLAMP`, `schema`, `protocol_sha256`,
`synthetic:true`, `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized` false. Require identical compact JSON
across profiles. Neither a general lower bound nor hardware evidence.
