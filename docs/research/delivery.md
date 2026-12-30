# Track outstanding installations, not just the last event

**Keep selective delivery and a target-specific marker as controls.
Reject the exception list as a general replacement for a directory.**
A reader can pick an owner *after* receiving a common grant and
still tell if the owner is current. But one entry in that grant can
hide nine missing decisions. Even the better recovery rule cannot
admit an eight-position group while one earlier position remains
uncovered.

[Delivery test](selective-delivery-protocol.md) · [Takeover test](delivery-takeover-protocol.md) ·
[Admission test](delivery-admission-protocol.md) · [Reproduction](selective-delivery-replay.md)

## Why a silent owner can sometimes answer

Consider a successful sale, an unsuccessful checkout and a read-only
transaction. Only the first writes business events. **All three**
advance the decision order and affect the request registry. A reader
asking about a previously absent ID cannot use the event head as a
freshness test. [The branched history](crossbar.md) demonstrates why.

Give the [publisher](../../crates/goals/src/synthesis/delivery.rs)
the complete, already selected decision. For each affected owner,
including the retry owner, send one change with the position of its
previous change. A missing middle change breaks the link. At the same
time, record the latest required position for that owner. Erase that
obligation only on confirmation that the *current* position and its
entire prefix have been installed. A delayed receipt cannot erase a
newer obligation.

The reader gets a grant listing **only the outstanding obligations**.
The target can be chosen later. A listed owner may already have caught
up; it can answer if its prefix reaches the required position. If not
listed, it must never have been touched or have already confirmed its
latest change. It need not process the other owners' decisions.

This inference needs four things: complete routing, an authenticated
cut, a monotone installed prefix and the **same live incarnation**.
A restart revokes the old installation, receipts and grants. Even a
historical pin cannot bypass current permission. A pinned read can
outlive unrelated decisions; a current read cannot reuse an old cut.
The model uses private message constructors and shared in-process
fences. It does not establish a distributed fence or physical survival.
If the publisher omits an affected key, even a genuine empty exception
list can be wrong. The protocol cannot verify its own relevance oracle.

## Strong alternatives

* [Calvin](https://cs.yale.edu/homes/thomson/publications/calvin-sigmod12.pdf)
  orders partition-relevant batches by sequencer and epoch. Empty
  progress still has a cost. [Naiad](https://microsoft.com/en-us/research/wp-content/uploads/2013/11/naiad_sosp2013.pdf)
  tracks outstanding work to determine when a time can close. Neither
  observation by itself gives a durable retry or a recovery budget.
* [Harmonia](https://arxiv.org/abs/1904.08964) tracks outstanding
  writes by key in the network. Here the relevant difference is
  *unconfirmed installation* of selected decisions per owner, not
  merely a write in flight. [FoundationDB](https://www.foundationdb.org/files/fdb-paper.pdf)
  uses tagged delivery. The [version-vector proposal](https://forums.foundationdb.org/t/question-about-sigmod21-paper/3240)
  is a particularly close control for attaching a relevant version
  to reads. This is not a claim about deployed versions or novelty.
* Keep an exact last-touch directory. For one known target, attach its
  necessary position at the fence. For a late target, route the read
  through the ordering service and stamp it there. This **marker**
  trades work on every read for a small message. It need not cost a
  second network round. An authenticated copy-on-write tree instead
  pays for changed paths and a proof. Give it direct proof availability.

## Finite information and delivery checks

The [prefix experiment](../../crates/goals/tests/delivery.rs) crossed
all seven nonempty destination sets at each of four positions for
three owners. Each owner could install any prefix and confirm any
prefix of that prefix. The ordered oracle, persistent directory,
marker and common grant agreed on all **2,754,909** owner checks:

| Across 2,401 histories | Count |
|---|---:|
| Joint application/receipt states | 918,303 |
| Complete answers / refusals for missing work | 1,234,707 / 1,520,202 |
| Complete while return confirmation was behind | 842,376 |
| Idle-owner answers | 17,973 |
| States with at least one owner ready and one not | 683,712 |
| Addressed updates / all-owner deliveries, once per history | 16,464 / 28,812 |

These counts describe exhaustive cases, not rates or probabilities.
The marker and the directory need exactly the same last relevant
position. The common grant has no correctness advantage over them.

## On an ordinary reopened history

The [reference test](../../crates/reference/tests/selective.rs) merged
the known submission schedule and branch orders of the
[guarded fixture](../../crates/reference/tests/crossbar/history.rs).
The order of main non-writes is known from this fixture, not inferred
from its event feed alone. Effects include full committed versions
and a separate decision with order and a binding to scope, base and
intent. Grouping by owner within each decision gave **170 addressed
updates versus 884** for all 52 decisions sent to 17 owners. Sixteen
owners were active, one deliberately idle. This compares delivery
counts, **not** bytes, speed or total messages including confirmations.

One grant preceded the read set. The
[reader](../../crates/reference/tests/selective/projection.rs) saw
owner streams and cut metadata, not the ordinary store. It scanned
local entries; this is not an indexing benchmark. The store supplied
the separate oracle. The answers agreed on 6,858 latest lookups over
all 54 branch cuts (including 400 inherited hits and 13 tombstones),
74 outcome lookups (including 22 misses) and 54 range probes.
The range asks whether any mutation reached `[r2/0010,r2/0022)`,
not whether the last such entity is live. It required all 17 streams;
the comparison used 7,850 logical contacts. Checking just the owner
of the lower bound missed a real insertion. Looking for a private
receipt at the main owner's address also produced a false miss.

Withhold each of the 170 updates in turn. The missing owner refused
every time; the other 2,720 owner observations stayed exact. Broken
links rejected 879 later changes. All 185 affected point or outcome
checks and all 170 conservatively gated ranges refused. Delivering the
missing updates and their suffixes took 1,049 posts across the trials.
Every repaired prefix matched before **and** after the return receipt.
Three stale grant/fence combinations failed at the last read-only
decision. These are diagnostic projection replays, sometimes longer
than eight positions, **not** schedules admitted for takeover.

## How much must a common grant distinguish?

**Why not one dirty bit?** Suppose an owner applied step one. Two
histories have the same dirty bit because the receipt has not come
back. One ends the owner's work at step one. In the other, step two
also affects it and has not arrived. A bit cannot distinguish them.

More generally fix a clean base and `H` later slots. Let each of `P`
owners have an identical local sequence up to its own length `xᵢ`
between zero and `H`. The first `xᵢ` slots touch it. For any two
distinct vectors, choose a differing owner and deliver the shorter
prefix in both. Local observations match and required answers differ.
Thus an exact common message with no other information or fallback
needs `(H+1)^P` distinguishable values. With at most `K` nonzero
coordinates the count is `Σⱼ₌₀ᴷ choose(P,j) Hʲ`.

The [enumerator and rank decoder](../../crates/goals/tests/delivery_codes.rs)
checked 275,534 pairs across all four-owner caps and 14,176 local
decodings. At 256 owners and eight slots, the minimum fixed widths
for one, eight and unrestricted nonzero coordinates were **12, 73
and 812 bits**. This is a bound for the stipulated clean-base family,
not a universal lower bound on a directory or a ready-made codec for
arbitrarily old outstanding changes. Authentication and scope are extra.

## The bill moves to the writer and the fence

The [byte screen](../../crates/goals/tests/delivery_cost.rs) charges
64 B common plus 10 B per outstanding owner, an 8 B previous-position
link per effect, and 10 B per return. Distinguish no return sent from
a lost return that still costs bytes. Count delayed traffic even if
it arrives beyond the tested window. These are payload floors, not
device measurements or RPC charges.

At 4,096 owners and five recipients per decision, a rotating workload
gave the following common grants. A grant is issued after the turn's
arrivals, before the target is known.

| Confirmation delay in positions | Peak listed | Largest grant | Over hot limit / 1,639 |
|---|---:|---:|---:|
| 0 | 0 | 64 B | 0 |
| 1 | 5 | 114 B | 0 |
| 8 | 40 | 464 B | 0 |
| 50 | 250 | 2,564 B | 1,590 |
| No returns | 4,096 | 41,024 B | 1,590 |

For the same hot five, even no confirmations left a 114 B grant.
That says **nothing** about whether those owners could serve. The
exact vector at 4,096 is 32,832 B, the routed marker 74 B, and the
optimistic tree proof including the common header 456 B. The latter
also needed up to 928 B of changed nodes per rotating decision at
32 B per node, counting shared ancestors once. The marker still
requires an available sequencer and a current tail table.

Across 45 scenarios, 83,391 of 419,355 grants exceeded the 2,560 B
staging allowance; 55,470 exceeded the separate 2,745 B transfer
headroom. The first failures were 250 and 269 entries respectively.
That headroom uses the earlier 5,351 B point inside the
[one-contact ceiling](resident-history.md) at 16 GB/s. It is not
a point SLO or proof of a joint fit. The publisher still needs
at least 8 bytes per owner for exact tails (524,288 B at 65,536),
in addition to the outstanding set. It cannot hide those bytes in
the grant allowance.

At 2 decimal PB in the [four-value workload](incremental-order.md#four-workloads),
eight or five writes per eight positions mean 5.30 or 5.93 trillion
owner effects if all four entity owners differ from each other and
from the retry owner. One retained link per effect costs **42.37 or
47.46 TB per copy**, another 70.06 or 78.47 MB/s to copy in seven
days. A return for every effect costs 52.97 or 59.32 TB in transit.
These are additions, not complete costs. Neither the stated byte
screen nor the synthetic fixture proves the availability of the
protected order, authenticated selection, repair or replacement.

## Count positions at recovery, not names

The [aligned recovery](../../crates/goals/src/synthesis/delivery/takeover.rs)
experiment revoked the old generation in 81 cases, mounted 648 base
effects and reissued 324 tail positions. With one destination held
back, 171 reads were ready and 72 refused. Fresh authorization was
required even for a complete prefix.

Now suppose A misses position one. B installs positions two through
nine. If the last eight do not affect A, only one position needs
repair. If all affect A, nine do. Both grants can list just A.

The [alternative](../../crates/goals/src/synthesis/delivery/remount.rs)
starts from independently installed prefixes and the protected
directory at the selected cut. It follows previous-owner links
backwards and reissues only the missing fragments in forward order.
A shared position is fetched once. Count the **union**, including
any other reserved recovery work. A missing record is not an empty
one. The same links work with the ordinary transactional directory.

| Nine decisions, two owners, one stopped | Cases admitting all nine / 39,366 |
|---|---:|
| Best aligned checkpoint before the first omission | 13,122 |
| Inspecting the actual union after the fact | 38,342 |
| Reserving capacity **before** every single position | 37,830 |

All `3⁹` sequences over A, B and both were crossed with either
stopped owner. The [walk](../../crates/goals/tests/delivery_remount.rs)
matched a full inspection of missing positions. A further 441
combinations of overlapping prefixes and separate reservations
admitted 182 by union versus 135 aligned. The model charges the
installed base separately. It assumes the surviving prefixes, directory
and selected position locators are verified and usable. A volatile
grant cannot supply them after a crash.

**Why 512 fewer cases before admission?** The first eight positions
all affected the stopped owner. The ninth would have been installed
immediately at its peer, but a crash before that installation would
leave nine at risk. There are `2 × 2⁸` such cases. It is unsafe to
borrow the future success.

## The adverse case that stops this design

The [credit test](../../crates/goals/tests/delivery_admission.rs)
reserves the entire next group before any completion. A position
releases its credit only when **all** required installations are
durably confirmed. A cumulative confirmation can retire older work
even if it is too old to clear the latest read obligation.

With one initial gap and unrelated subsequent work, the aligned rule
stopped after eight of 64 offers. The union rule admitted all 64 at
group widths one, two and four. **At width eight it also stopped
after eight.** Repeated missing work at the same owner stopped both
rules by eight. These are first forced waits, not measured throughput.

Do not shrink the group for a free win. The [protected service
price](protection-077.md) depends on how much useful payload each
durable operation can cover. More frequent starts must be funded.
Retain the marker, the mixed-prefix comparator and the prospective
credit test. Reject using a small exception list as proof of safe
progress. No change to engine authority or production follows.
