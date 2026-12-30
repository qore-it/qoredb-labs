# Where is a deep key's winning selector page?

R4 with R2. [Folio](folio.md) could not place a seventh version of
one key in a six-entry selector. [Select](select-024.md) gives the
caller a run. [Temporal columns](column-order.md) exploit repeated
times but revert to paid traversal when the pattern changes.
Now allow **any** grouping of a deep history, even after seeing every
event time. Give both the ordered vector and the best layout the same
free computation and direct addressing of the key itself.

Take `d` recorded versions at positions 1 through `d`. Assign them a
permutation of `d` distinct effective times. Keep one selector copy
per version before redundancy, six selectors per page; no auxiliary
copy that can answer a probe. Given just a recorded pin (latest)
or an effective bound at the final pin, resident advice must name
one logical page containing the winner before fetching any page.
All history-dependent state available to the route counts as advice.

* For one fixed pair of page answer functions, count the permutations
  they could cover. Compare a fixed layout ordered by recording, one
  ordered by effective time and offline regrouping. Exhaust `d=6`
  and capacity two across every permutation and every grouping into
  full pages. Try an adversary changing one axis while preserving
  the other, and a seventh version after six. Test a real winning
  lookup, not a chronology histogram. Check the two-axis result
  against a scan for every `(recorded pin, effective bound)` in
  small cases, with separate ties, inherited branch pins, deletes,
  restore, no eligible value and late corrections. No inference of
  absence on a missing page or revoked view.
* For `d=6,7,12,24,96,384,1536` and page capacity six, compute a
  conservative lower bound on routing bits per complete key.
  Repeat independently across `floor(901 F/d)` keys (`F` from
  [the price](folio-service.md)). No double counting of shared
  history. Compare one and four complete copies at 2/10 PB. Give
  a version-ordered control a fully paid exact vector of clocks.
  Include larger pages or a second paid probe as separate escapes,
  not a free relaxation.

**Prediction:** even if grouping is chosen after seeing the order,
one probe on each axis needs information about which versions
share pages. Stop at a memory contradiction, hidden second access
or wrong selection. An information lower bound need not be attainable
and does not exclude adaptive routing or extra durable copies. No
physical timing, performance or qualification claim.
