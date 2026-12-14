# Edge 023 second diagnostic — a root for a run of sealed stars

Freeze after the [direct-entry diagnostic](edge-direct.md). Direct
`423d9476c263a922c14de6b66bde571da9080e9ad64bfe3ae49947463dd1c302`,
direct prices `3192ca8931647f06ad6a0084de9d7b5e27e45177d01ac41c267822dd342fad3e`,
joint `7d04c1cf9dd2022244d9e8a5ab9dfb89268ae0bbd2456b098cfcde8f7d0601cc`.

The 64 B per-version entry still needs at least 970,688,000,000 B
resident for a 2 PB all-large, uniformly queried history to cover
the 48 raw Log cases at 512 B allocation with throttled repair.
Change the dependency. Suppose a trusted temporal selection already
names a stable immutable **ordinal** within a sealed, same-cohort
run. It must still supply the exact view, epoch, order and branch
and check the independent current fence. This does not eliminate
that service or its price. If a separate cold ordinal lookup is
needed, charge it and keep that result.

Place the 25 One records of each star at deterministic offsets in
an immutable array. Use the same shared group and concatenate an
additional `32d` B of binary sibling hashes to every record. A star
leaf binds its ordinal, exact nine-view descriptor (including all
scope fields) and original group root. A 64 B root entry per
`2^d` stars binds the run, lengths, layout generation and root.
No extra per-view map. Use the original 64 B guard and at least
`4516 + 32d` total bytes, rounded up to 512 B or 4096 B. Share no
raw records or runs across cohorts. No selective authorization
from an old proof. Keep 022's earlier temporal and policy charges.

**Prediction:** depth 18 takes 5,092 B before rounding, depth
19 takes 5,124 B. The next allocation step may be decisive even
though its root set is half as large. Price depths 0 through the
minimum height for a single root, both PB sizes and helper prices,
raw Log with steady replacement, separate additive control, and
once versus per-append construction. Check all IDs. Keep every
direct charge including the 576 catalog bytes and 64 B read as
conservative authority overhead. Reprice the record length, remove
the **separate** index fetch only on a resident-root hit. Charge
64 B per live root and another 64 B memory lookup. Report the
miss ceiling with the same 4,160 B guarded index record; include
zero and 100%. Count the first generation of a run as **unsealed**
until the whole group exists. Bound time and staging for one
cohort at the old offer rate and one-thousandth that rate; the
prior authority is still needed throughout. No immediate service
credit for unbuilt runs. Filling a run at a new epoch cannot
retroactively justify release.

Smallest physical test: seal **64 distinct** complete One stars
at depth six and 5,120 B each. Close, reopen, and answer each of
14,400 logical windows using one independently selected root and
one fixed-offset record. Reject swapped paths or ordinals,
changed lengths, stale roots and a grant withdrawn after lookup.
Charge record bytes and the complete root. Distinguish this
plain-file test from the earlier coded fixture; deep plans are
**planning only**. Stop on any admitted substitution. No measured
PB claim or learned policy follows.
