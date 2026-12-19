# D063 · What has to change before a faster device matters?

**At 10 PB the replacement traffic alone exceeds the shared link.**
Across 60 designs the least demanding case needs at least **122 Gbit/s**
including order and reserve, beyond the 100 Gbit/s menu. Even with
separate ingress, the witnessed caller sequence leaves at most **24,392 ns**
for persistence. No design fits the 32 µs probe under that sequence.
These are necessary service prices for generated workloads, not measured
device speeds or general lower bounds on database architectures.

[Admission](finite-protocol.md) · [Frozen plan](finite-plan.json) ·
[Capture](finite-inputs.json) · [Decision](finite-063.json) ·
[Replay and report fields](finite-replay.md)

## What changed from D062

[D062](convergence-062.md) found twelve hypothetical survivors only after
removing three resource limits together. Its steady branch-drift calculation
left 29,271 ns for eager borrowed postings and 30,695 ns for a secondary
at 10 Gbit/s. That calculation did not serialize all the caller's reads
or share the decision link with replacement. It remains a control, not a
proxy for a complete transaction.

We reproduced the original 468-design report before pricing the indexed
order with five serving choices, three placements, two repair geometries
and two priorities. One allocation has to fit all seven workload rows
and both term distributions. The new allocation replaces each row's old
device, provision and worker counts, not its failure, traffic, growth,
memory or space obligations. Thus the two floor rows now exercise the same
load. Owners scale with PB; the shared ingress link does not.

The search tested **3,854,347 integer allocations** across 19,200
design/link/owner/width coordinates, including a separate-ingress control.
It stopped a failing allocation at the first failed regime, and a coordinate
at its first pass. It never inferred a pass from a larger budget. There
were **16,807,044 audited queue phases** in the search. The 46 successful
cold coordinates all used separate ingress.

## The replacement bound

Use one week `T = 604,800 s`. In the [D029 accounting](../../crates/goals/src/frontier_space/cost.rs)
let `h` and `r` be the hot and cold site repair rates. Hot work needs
`2 × ceil(h/2)` ingress. Three needs at least `r` additional bytes/s,
Pair4 needs `2r`, and Array8 needs at least `3r`: for any slow-helper
share `x`, `5 × max(x, r − x) + x ≥ 3r`. Call the combined minimum `C`.
This is a bound on **these reconstruction paths**, not an assertion that
every code has the same traffic.

For the actual site obligation `S`, including its directory, at least
`R = ceil(S × C / (h + r))` bytes must arrive by the deadline.
Summing the phase ceilings can only increase the bill. Let `O` be the
largest projected ordering byte rate across the individual windows
and sustained loads. Even granting the entire 40 ms queue allowance
at the deadline, the paid rate must satisfy
`B × (T + 0.040) ≥ R + O × T`. After reserve each Gbit/s provides
100,000,000 B/s. The shared cap is the **smaller** of this link and
the provisioned cold ingress. The independent control still pays for
both links; it does not charge the order stream to the cold one.

| Array8, no postings at 10 PB | Group of 64 | Separately addressed unit |
|---|---:|---:|
| Site obligation (B) | 2,358,266,216,795,600 | 2,363,702,095,399,600 |
| Minimum repair ingress (B) | 7,054,881,939,330,682 | 7,071,143,666,490,503 |
| Order (B/s) | 442,266,950 | 442,266,950 |
| Minimum paid ingress (B/s) | 12,107,084,171 | 12,133,971,946 |
| Necessary integer Gbit/s | 122 | 122 |

The cheaper directory does not win: a scattered repair can force a
whole group to be read. Nor is **122** a pass. It is where this particular
impossibility argument stops. For the unit layout, a 100 Gbit/s shared
path must avoid or move **at least 1,290,626,317,850,503 B** of weekly
ingress, even before other constraints. A faster selector cannot do that.

## Why postings change the answer

At the largest provision (300%, eight owners per 2 PB, sixteen lanes
each) with separate ingress, **10** designs pass the cold calendar
with D029's term distribution. With the later Guarded distribution
only **two** pass. Both are Array8, unit repair, exact scan. Moving
postings off the commit path does not make their construction,
retention, replacement or fallback free.

| Calibration | Useful B | Puts | Postings | Distinct terms | Borrow B | Literal B |
|---|---:|---:|---:|---:|---:|---:|
| D029 | 724,992 | 1,536 | 9,214 | 1,839 | 139,992 | 790,623 |
| Each later Guarded window | 9,440 | 20 | 600 | 600 | 16,800 | 25,660 |

These are 12 B per term/document pair and 16 B per dictionary entry,
plus term bytes for Literal. The generated texts deliberately expose
high distinctness; neither distribution represents a customer.
Under branch drift at the largest separate price, Array8 unit
foreground-first Borrow misses the replacement week by **40.85 TB**
for Run and **53.03 TB** for Side. Literal also exceeds the 32 PB
space allowance at 2 PB. This is not a general rejection of indexing.

For the two scan designs, all three minimal owner/lane alternatives
are `(2,11)`, `(3,8)` and `(6,4)` per 2 PB. At `(2,11)`:

| Priority | Previous → first passing provision | Branch-drift peak cold queue | Reserved private B at 2 PB |
|---|---:|---:|---:|
| Foreground | 178% → 179% | 451 → 0 ms | 232,488,960 |
| Recovery | 209% → 210% | 386 → 0 ms | 232,488,960 |

The burst requires 14,293,401,688 pool B/s before repair. At 178%
the 120-second excess alone costs 451 ms. Recovery-first also pays
297,637,487,970 pool bytes for the burst's replacement share before
serving that demand. Both failing neighbours still met the 900 s and
weekly byte deadlines. A deadline-only comparison would miss the queue.

## The caller remains on the clock

The selected D047 traces contain **68** named exchanges for ten D048
records. The local paths exchanged 455,051 B. Remote requests cost
196,433 B, responses 54,224 B and unanswered third-voter requests
190,144 B, including framing. Before pricing, the independent history
checker reconciles all packets and all record bytes, including the
abandoned tail. The larger of the active offer and record replaces
that one request, with eager posting bytes added once. The withheld
voter still receives its original request. Each outgoing group and
each reply rounds up separately. Local work uses the stipulated CPU,
application and per-read charges, not a measured local transport rate.

The later Reply windows require `View, Observe, View × 7` before
`Offer, Publish, LearnRun, View, Follow`. Every read includes the
current-term check. At 100 Gbit/s, Reply:2 costs 14 round trips
(56,000 ns), the 16,000 ns caller turn, 7,000 ns decision and
application, 1,800 ns validation, 11,000 ns local reads and 4,640 ns
for 57,873 projected wire bytes. Against 120,832 ns that leaves
**24,392 ns**; one more ns misses. Even zero wire time leaves just
29,032 ns. A second dependent force halves the per-force allowance.

| Gbit/s | Recorded scan / Side ceiling (ns) | Coalesced scan / Side ceiling (ns) |
|---:|---:|---:|
| 10 | impossible | 6,728 |
| 11 | impossible | 10,930 |
| 12 | impossible | 14,437 |
| 25 | 10,503 | 30,755 |
| 40 | 17,449 | 35,767 |
| 50 | 19,766 | 37,436 |
| 100 | 24,392 | 40,776 |

The hypothetical control saves **only six round trips** between
identical views after Observe. It keeps every byte, observation,
caller turn and response. At 100 Gbit/s the limiting window moves
to Guarded:2 (75,520 − 34,744 ns). Eager Borrow and Literal have
recorded ceilings of 18,881 and 15,975 ns respectively. Only the
**combination** of coalescing and separate ingress admits the two
scan choices at 32 µs, starting at 40 Gbit/s on the menu. No such
overlap was observed or proved legal. The best local paired step,
646,641 ns, is not a candidate.

## Exactness and independent checks

* The ten generated windows hold 80 positions in four histories:
  74 commits, 296 Puts, 139,712 useful B and 237,568 record B.
  The [rank probe](../../crates/goals/src/convergence/finite/rank.rs)
  checked all 84 prefixes including genesis. **4,056** comparisons
  matched a separate exact scan, including 858 with an eight-position
  suffix. The test uses unique keys per history, exact rational scores,
  deterministic ties and an intentionally small fingerprint to exercise
  collisions. Withholding a dictionary representative does not revoke
  access to its authorized source; denying a key removes it from both
  the hits and corpus. Missing authority returns unavailable.
* Ignoring coverage lost answers in eight controls; ignoring the suffix
  did so in four. The diagnostic meter includes 66,206,496 B of
  prefix reconstruction in 97,660,735 B examined. This deliberately
  expensive correctness check is **not** a production index or proof
  that the D029 search price is achievable. Search scope and catch-up
  stability at scale remain open.
* The [phase audit](../../crates/goals/src/convergence/audit.rs)
  checks conservation and the next unfundable byte. A [second solver](../../crates/goals/src/convergence/finite/reprice.rs)
  uses the D062 demand builder but searches feasible restored bytes
  within each phase and checks the crossing and its neighbour, or the
  terminal failure. It does not assume monotone provision. The
  [clock audit](../../crates/goals/src/convergence/finite/hot/audit.rs)
  funds every row at each claimed endpoint and rejects the next ns.
  Separate integer calculations reconciled both scan growth bounds,
  the four queue observations and the ten captures at all 35 link/layout
  combinations. See the [verification record](../verification.md#finite-service-prices--2026-12-19).

## Research implications

| Primary source | Transfer to this comparison | What does not transfer |
|---|---|---|
| [Aurora, §§2.1–2.2, 4.2.1](https://doi.org/10.1145/3035918.3056101) | Follow the durable record, its destination and repair. Price the real body, not just a final reference. | Its placement, quorum latency and recovery bandwidth are not QoreDB evidence. |
| [Park and Ousterhout, §§2, 3.1, 5.1](https://www.usenix.org/system/files/nsdi19-park.pdf) | Make the precondition for overlap explicit and preserve a dependent path. | Repeated calls do not establish commutativity, a valid common barrier or early ACK authority. |
| [PerfIso, §§3.1–3.2, 6.2](https://www.cut.ac.cy/digitalAssets/122/122275_12018-ATC-PerfIso.pdf) | Compare service sharing with explicit separation and account for the displaced work. | CPU isolation does not demonstrate independent media or links. |

Keep Native, indexed outcomes and deterministic compression. The next
comparison must change where repair bytes flow **and** show a legal
decision path. Test upstream reconstruction against direct repair,
charging every intervening link and helper. A wider shared network or
one narrow device result must not silently replace the control. Do not
start a physical repair trial or train a selector on an empty feasible set.
