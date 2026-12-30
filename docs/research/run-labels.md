# Stable positions are not a directory of request IDs

**Keep the event source, change the way requests are located.**
The [rollover trial](rollover.md) could reopen an old logical position
after storage and format changes. An opaque request ID does not tell
the reader that position. A correct static label can locate a member
of a small archive, but retaining a separate immutable run for each
day eventually makes the routing information itself too large.

[Frozen comparison](run-labels-protocol.md) · [Fresh-miss challenge](run-labels-stress.md) ·
[Temporal result](page-colours.md) · [Ranked join](rank-bridge.md) ·
[Replay and pins](expansion-replay.md)

## A label is allowed to be wrong about a nonmember

During installation, check that every retained `(domain, branch,
request ID)` maps to a set containing its true run. Verify the actual
slots against the ordered inputs, not just an index's digest. When
a caller asks about a key, check the protected hot tail and compare
the full scoped identity in **every candidate**. A match still has
to agree with the original intent. No match is a negative only when
coverage, installation and permission are current.

The [file probe](../../crates/reference/tests/run_labels.rs) places
the first 44 decisions together and seals decisions 45–51 separately.
This deliberately small split is not a day of ingest. Decision 52
remains hot. It converts a genuine main-branch miss into a read-only
receipt without advancing either event head. The private branch
already had the same request ID. The stale answer was refused.

The [packed retrieval map](../../crates/reference/tests/run_labels/map.rs)
assigns three cells in disjoint ranges per name. Remove an edge with
a unique cell, then assign its label in reverse removal order using
XOR. Rebuild with another seed on failure, refusing after 4,096
attempts. Every nonmember still gets an in-range label. Of 4,096
generated absent IDs, 413 routed to an **occupied** page. A digest
of a deliberately misdirected map was not sufficient: one genuine
page omitted the requested member while the correct page held it.
Admission refused both misdirection and an omitted member whose
label failed, a wrong seed, a foreign scope and an old decision cut.

### Actual sector reads

For each policy remove home B and site 0, then reopen separately
with site 4 or site 1 also withheld. Site 4 puts point reads under
pressure; site 1 affects receipt reads. Each of ten passes checked
52 exact outcomes including eight non-writes, 52 changed intents,
76 selected fresh misses and 36 ordinary branch point probes including
late events and a deleted winner. One uncovered old position still
leaves nine positions with a proposed group of eight. Revocation and
re-grant, a damaged map and losing a verified file could not release
an old operation.

| Policy | Route bytes | Reads over 52 retries, P / R loss | Reads over 76 misses, P / R loss | Peak miss, P / R |
|---|---:|---:|---:|---:|
| Search eight runs | 0 | 416 / 416 | 608 / 672 | 8 / 22 |
| One checked 64-bit mask per run | 64 | 55 / 55 | 45 / 51 | 2 / 3 |
| Sorted complete key-to-run directory | 459 | 51 / 51 | 0 / 0 | 0 / 0 |
| One static label over all 51 | 47 | 52 / 52 | 76 / 84 | 1 / 3 |
| Base plus one of seven additions | 29 | 104 / 104 | 152 / 168 | 2 / 4 |

The directory can certify a negative itself because it stores
every exact scoped key. The masks are not exact; a clear bit can
exclude a run after complete installation, but a set bit requires
a real check. Do not extrapolate their sample false positives.
The two-probe route shifts the second symbol by one vertex within
the same four-site rotation. Of all 120 loss pairs, none forced both
symbols to reconstruct. Worst-case reads fell from six to four.
This also checks whether the best two-probe price is geometrically
possible. It does not demonstrate balanced service at scale.

Each alternative wrote and read back 3,039,232 B of base files and
401,408 B of additions. Both admissions together read 13,762,560 B
to check the immutable inputs and roles. The single-label arm wrote
17,028 B of two-home bindings over both publications and read them
twice. Cold reopening after loss read 3,014,881 B. The fixture also
checks every mounted file's liveness at release, a cost that grows
with the number of runs. This is **not** a scalable startup or fence.
The two candidate setups have different working sets; the builder,
unpacked scratch, local metadata calls and oracle are not free service.
In the separate rebuild simulation the all-member map visited 3,040 B
of names and emitted 308 B over eight builds. The seven delta builds
visited 224 B and emitted 182 B. No additional archived copy is
available to the reopened serving path.

## Information a route must carry

Let `N` distinct public names be assigned arbitrarily to `m` runs
of known sizes `n_i`. There are `N! / ∏ n_i!` assignments. Give the
reader even the set of names for free, but no other information
about their locations except the advice being priced. For a fixed
advice string, mapping each name to at most `k` runs covers at most
`k^N` assignments. Divide the two counts and take log base two.
The resulting bit floor applies even to a learned function. It
excludes adaptive storage reads and guaranteed placement information
in the caller's ID. It is **not** an impossibility result for the
database or for an index partitioned by key.

The [counter](../../crates/goals/tests/run_bounds/count.rs) checked
all 2,520 assignments of eight members to four equal runs. For two
choices, 1,287 list multisets cover all cases up to renaming keys.
The best one covers only 36 assignments; at least 70 advice states
are needed. With one choice the maximum is one; with four it is 2,520.

Two useful refinements:

* **One large base.** For a base of `B` members and `D=N−B` others,
  weight the base label by `w=B(k−1)/D` when `w>1`. The product of
  allowed label weights is at most `(w+k−1)^N`. Each legal assignment
  contributes `w^B`, so divide by it. Even if one choice can always
  be the base, a second choice still has to distinguish the additions.
* **Moving selected members.** Give up to `e` members free exceptions
  from their original placement. For fixed advice at most
  `sum(j=0..e) choose(N,j) k^(N−j) (m−k)^j` assignments are covered.
  This counts the identity of the exceptions, not just their number.
  For `e/N < 1−k/m`, upper-bound the sum by
  `(k+(m−k)z)^N/z^e` at `z=ek/((N−e)(m−k))`, using `k^N` at zero.
  At or above that fraction take no exclusion from this bound.
  This is a snapshot movement condition, **not** a daily rewrite rate.

All logarithms use [directed integer intervals](../../crates/goals/tests/folio_pilot/logs.rs).
For factorials bound the sum of natural logs between the integral
and the integral plus half the final log. Round the advice floor
down. A count not excluded need not be achievable.

### Does this say anything about fresh misses?

Not from the free-name relaxation alone. For the [additional
stress case](run-labels-stress.md) count **all** resident advice.
For each fixed routing program and outage, either there are
`N+180,100` or more names needing over `k` probes, enough to choose
a one-second batch of distinct misses, or there are fewer. In the
latter case let `p_i` be the fraction of the `2^128` possible
identifiers whose probe set includes run `i`. Then

`sum p_i ≤ k+δ`, with `δ=m(N+180,100)/2^128`.

For independent name draws into the known run sizes, the probability
of including every member's run is at most
`∏ p_i^n_i ≤ ∏ ((k+δ)n_i/N)^n_i` by weighted arithmetic–geometric
mean. Both `Nδ < 1/2` and the collision union bound `<1/2` hold on
the tested sizes. One bit covers replacing `k+δ` by `k`, another
conditioning on distinct names. Multiply by the number of possible
advice strings. This still requires at least **3.071 TB** and
**6.830 TB** respectively at the most generous direct probe counts
below. This is a fixed, non-adaptive list for each query, adversarial
fresh demand, no batching or inter-request reuse. It is not a
typical-case prediction.

## One service and memory budget

Keep the [Folio split](folio-service.md) with full packing, 3× ranges
and one hot day. At 180,100 independent checks/s, each added direct
sector costs 92,211,200 B/s. The two failure classes must pass at
the same placement. Even giving every additional read the direct
price, the 2 PB point-exposed case allows two candidate probes total;
the third misses. If every R probe amplifies, only one fits there.
The following is an **optimistic ceiling**, not a measured target.

| Retained PB | Old runs by day | Most direct probes | Fewest probes not excluded by a single 2.048 TB route | Minimum TB at two probes, one copy |
|---:|---:|---:|---:|---:|
| 2 | 231 | 2 | 10 | 3.071 |
| 10 | 1,157 | 141 | 616 | 20.639 |

At 2 PB, moving even 10% of the names still requires 2.554 TB
for two probes. The first fraction not excluded is 222,033 ppm
with one copy, 707,135 ppm with four. A direct 16-byte name array
plus packed run labels would cost 60.97 TB per copy. Even a filter
spending one bit per name at 10 PB costs 2.249 TB before replication.
These numbers are not a lower bound on the space of every filter.

**Changing the assumption matters.** Give away one compact old run
and leave only seven recent ones. Now two probes need at least
38.22 GB of advice per copy at either scale. This does not pay for
maintaining that base. The [price calculation](../../crates/goals/tests/run_bounds/service.rs)
uses a 20 B header and `3 ceil(7N/15)` cells at `ceil(log2 runs)`
bits each for large maps. This is a width sensitivity, not an
allocation: the test codec supports 255 labels and at most `2^24`
cells. Charge four daily installations with readback, a monthly
audit and one replacement including verification. At 2 PB:

| Map | Packed size per copy | Additional MB/s without key input | Including a daily 16 B/name read |
|---|---:|---:|---:|
| All daily labels | 5.021 TB | 497.56 | 1,161.72 |
| One base plus seven days, one label | 1.883 TB | 186.59 | 850.74 |
| Always probe base; map seven days only | 57.19 GB | 97.88 | 118.05 |

The last row includes one extra direct probe. At most 105.18 MB/s is
available. Even reading just the incoming day's names while somehow
maintaining the same compact output costs 100.76 MB/s. This leaves
**44,199 B per search at 100/s** if nothing else uses the remainder.
The [ranked join](rank-bridge.md) read 12,965 B on one small dense
page but also paid 35,261 B to open, kept a resident inventory and
rewrote the suffix on extension. Those are different workloads.
Do not add them as independent fit claims, or assume the inventory,
older index, foreground work or erasure is paid.

Nor can both directories spend the same RAM. Independently permute
effective ranks within each deep key and assign opaque requests to
runs. At fixed shared advice the compatible pairs are at most the
product of the two individual maxima. Thus the [temporal page
floor](page-colours.md) and run-label floor add even with joint
encoding for this independent family. At 10 PB, depth 24 and a
coalesced base plus seven days, the one-probe floors separately
need 1.922 TB and 0.158 TB. Together they exceed 2.048 TB.
This does not add Folio's singleton pilot to the same keys.

## No preset lifetime

With equal bounded daily runs, arbitrary membership and a fixed
probe count, even the information floor grows as `N log₂(m/k)`
up to the factorial rounding terms. At two probes, 16 to 65,536
full runs raise the floor from just under three to just under
fifteen bits **per member**. Even if half the original labels may
be wrong, the floor still grows. Buying a fixed amount of RAM per
new unit cannot support this particular direct map indefinitely.
With 2,048 GB fixed, the two-probe necessary screen first excludes
166 completed daily runs for one copy or 56 for four. These are
not product lifetimes. More capacity, different grouping, moving
history or paying adaptive index reads changes the question.

Keep the [expandable position route](rollover.md). Stop treating
receipt arrival day as a permanent address that must be recovered
from bounded resident advice. The next comparison should price a
request-key partition that can split independently of old event
packs, including its own durable lookup, coverage switch and repair.
No current result establishes indefinite operation or a release.
