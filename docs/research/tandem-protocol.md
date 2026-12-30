# Tandem: lookup in both directions after a split

Labs `d3fce331`, 2026-12-30. A [Bobbin](bobbin.md) ordinal yields
a chronological owner slot. [Inlay](inlay-protocol.md) can change
the physical prefix while retaining old handles. Now remove any
two-slice-per-owner or fixed-layout condition. Give the decoder
the unordered names and a separate chronological handle for each
position, but not their pairing. One cold membership copy, capacity
`b` per page. A name nominates up to `f` candidate pages; a handle
up to `r`. Both lists must contain the actual entry's page. They
may depend on the complete shared advice but not a previous page
read, a free history-dependent hint, or an independently stored ID.

* Count arbitrary permutations of names over stable handles inside
  each original group of `n`. Grant unlimited pages, arbitrary mixed
  packing and free offline placement. Improve the product of list
  lengths by bounding the number of compatible perfect matchings
  after fixing one direction. Prove the bound; compare to [Page
  Colours](page-colours.md) at `f=r=1`. Exhibit a sharp case with
  multiple candidates, not just a lower bound. Test both directions
  by exhaustive small permutations and feasible placements, including
  an intersection that cannot fit and a failure of a weaker count.
* At 2 and 10 PB, test `b=21,28`, one and two candidates on either
  side, and one versus four copies in 2,048 GB. Locate the first
  excluded group size on a stated grid. Use directed arithmetic.
  Compare fixed chronological handles with additional identity-based
  hints paid inside a handle, and report the amount needed to evade
  the proof. Price comparable handle widths, remap and lifetime
  limits. Do not treat the floor as achievable RAM or charge the
  same information twice.

Prediction: unrestricted reorganization can still require too much
reverse-routing state on concentrated old cohorts. Stop on a counterexample
or an impossible information budget. Distinguish alternate handles,
adaptive reads, duplicate or coded membership and skew limits. Emit
`QOREDB_TANDEM` with `schema`, `protocol_sha256`, `synthetic:true`
and `hardware_timing`, `qualification_evidence`, `promotion`,
`deployment_authorized` false. Require byte-identical compact JSON in
debug and release. No physical or release claim.
