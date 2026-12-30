# How many different scores must a dense query consider?

R5 with R4. [Common comparison](second-growth-protocol.md).
[Rank Bridge](rank-bridge.md) rebuilt the suffix on extension.
Instead keep ordered members in groups keyed by term and the
document's exact frequency and length. Adjust membership and
corpus totals at transaction boundaries, preserving pins. As in
[Branches](branches-008.md), an edit **removes** an earlier match
even when the new document does not contain that term. Recompute
scores from the current totals; no cached winners. Charge group
enumeration, maintenance, lookup, tie handling and restart.

* Implement a bounded executable model. Compare a dense single-term
  latest and all-versions query with a full independent rerank and
  ordinary covered search. Check exact components, identity, ties
  and multiple pages. Explicitly handle multi-term conjunction by
  a paid exact fallback or refuse unsupported queries. Never use
  the reference answer to find candidates. Include selective,
  dense repeated and adversarial distinct classes; a small
  work cap must refuse rather than truncate silently.
* Extend a prefix by at least 62 changes without rebuilding the full
  suffix on each change. Include deletion, nonmatching replacement,
  restore, changing corpus totals, historical pins, late publication,
  policy change, missing coverage and restart from serialized state.
  Exhibit an invalid shortcut (stale order or suppressed hit).
* Record members, groups, updates, retained state, work on open,
  query and fallback, and what grows with cuts or time. If pinned
  copies, background scans or empty groups are required, charge them.
  A model comparison must not equate its counters with native Store
  costs or use an aggregate win to pay for an unbounded case.

Prediction: for repeated scores the first page need not visit all
members; the distinct-input case can give that advantage back.
Stop on a wrong result, hidden whole-list work, uncontrolled growth
or no advantage against an equally grouped control. No writer
latency, general availability, device or qualification inference.
