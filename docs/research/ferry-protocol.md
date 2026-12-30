# Can the location choice expire after a single settlement?

Labs `4f6b2e64`, 2026-12-30. [Thinnest](thinnest.md) excluded keeping
separate fixed-width choice tags on every old name under its pressure.
[Youngest](youngest.md) requires some index rewrites, not an event-source
replacement. Allow a temporary placement and **one** subsequent move
of the membership record. The outcome, request identity and event order
stay put. Keep the original protected decision and current authority.

Use full cold days of `D=15,560,640,000` names up to the 2 and 10
decimal PB planning checkpoints. Take a fixed unordered set of distinct
opaque identities with arbitrary assignment to days and within-day
positions. At each daily cut, every cold member must name one candidate
page before any storage read. Nonmembers may name any page. Grant the
decoder even the unordered set, within-target addressing and the
calendar. No other history-dependent inputs outside the advice being
priced. This does not grant a right to serve absent or unauthorized data.

* A permanent cohort contains one consecutive interval of whole days.
  Unsettled days are a suffix, each in fixed consecutive arrival tiles
  (32 names for literal pages). At closure take the entire suffix into
  one permanent cohort. Grant direct settlement on the last day of a
  cohort: no cut has to see that day in temporary form. No further
  merge, cross-cohort page or retained alternative route. Require a
  drained final cut; also test allowing an open last batch. Show whether
  that changes the lower bound. Consider arbitrary earlier lengths, not
  only fixed or doubling schedules.
* Count target assignments at each cut. Bound the **smallest peak** over
  all calendars via a constructive dynamic program, including a witness
  partition, its binding cut and a lower-bound certificate. Account for
  choosing the calendar after seeing identities. Check small calendars
  by independent enumeration and the assignment count against actual
  permutations. Use directed arithmetic and check the adjacent budget.
  Locate the first horizon excluded by 2,048 GB with one or four copies.
  Neither a prefix lower bound nor a surviving calendar is a decoder.
* Compare the no-merge and one-permanent-base extremes. Pass the same
  decision to [Landing](landing-protocol.md) with larger tiles and
  [the executable prefix route](prefix-route-protocol.md). Compare to
  [Run Labels](run-labels.md); its free old base is not a solution to
  this transition. Charge real routing and lifetime costs separately.

Prediction: the worst live suffix or accumulated permanent identities
can exceed the entire routing budget even if the final cut looks cheap.
Stop on a contradiction, calendar hole, false absence or no headroom;
do not optimize the same timing if even the offline envelope fails.
The result is specific to a one-probe, single-settlement calendar.
Output `QOREDB_FERRY` with schema, protocol SHA-256, `synthetic:true`
and `hardware_timing`, `qualification_evidence`, `promotion`,
`deployment_authorized` false. Compare compact bytes in both profiles.
