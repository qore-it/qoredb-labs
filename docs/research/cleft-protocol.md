# Cleft: how much must a sorted route remember?

Labs `36c60c4e`, 2026-12-30. [Shuttle](shuttle-protocol.md)
avoids [Tandem](tandem.md)'s chronological inverse dependency by
paying for full names on tape. Its membership router is monotone.
Test the best case for an entirely resident route, not raw pointers.

* Put `n` distinct names in one 128-bit ordered space. Grant any
  offline grouping into nonempty ordered leaves of capacity `b`.
  A fixed advice string maps **all** possible queries to a
  nondecreasing first logical page, selecting a window of at most
  `r` consecutive pages from that point, before any I/O. Require
  coverage only on hits. Give away dense numbering, computation,
  all physical addresses and the inverse. Count all history-dependent
  route state including models. Do not grant the unordered set.
* Vary the location of each disjoint cluster of `rb+1` consecutive
  names among disjoint blocks in a dedicated subrange. Every route
  must change inside each selected block. Bound how many complete
  inputs one route covers given only `n−1` possible changes, allowing
  arbitrary separators. Use exact small exhaustion to test the
  bound, its slack, and the need for monotonicity or a window
  restriction. Distinguish arbitrary orientations and empty-address
  spaces. Check a construction or upper control (packed separators)
  with explicit capacity and metadata assumptions.
* Use `n=3,586,439,360,000` and `17,994,439,360,000`. Test `r=1,2,3,4`
  and capacities including `4,8,16,21,24,32,36,64`. Check adjacent
  thresholds for one and four complete copies sharing 2,048 GB.
  Directed or exact integer arithmetic, report any rounding. Don't
  sum a worst-case cluster and a different [Pitch](pitch-protocol.md)
  history. No cost or correctness inference for an adaptive disk read.

Prediction: narrowing leaves can consume all routing RAM despite
perfect physical numbering. Stop claiming a free resident directory
when this happens. Emit `QOREDB_CLEFT`, `schema`, `protocol_sha256`,
`synthetic:true`, `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized` false. Compare compact debug/release bytes.
