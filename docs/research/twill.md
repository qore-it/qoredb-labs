# Twill: the changed items alone exhaust the renewal budget

**Stop optimizing refresh dates for this representation.** The
compact paid lookup appeared to leave 2.58 MB per 771 decisions.
With the actual one-base recipe, even the cheapest legal schedule
needed **36,984,519 B** against **34,247,640 B**. Giving away all
recipe headers and copy tags still left 36,278,444 B. These are
optimistic, unrounded prices on a generated history, not device
measurements or a bound on other representations.

[Plan](twill-protocol.md) · [Trace and replay](../../crates/reference/src/next/tree/pleat/price/twill.rs)
· [Item charges](../../crates/reference/src/next/tree/pleat/price/twill/items.rs)
· [Solver](../../crates/reference/src/next/tree/pleat/price/twill/solver.rs)
· [Reproduce](twill-replay.md)

## What changed since Pleat

At Labs `f93829fb`, [Eyelet Compact](eyelet.md) had a cheaper
selected order index and ten-byte version references. It still
checked the complete prior pack. [Skein](skein.md) measured how
many of those checks could share data **if** a previously checked
copy remained sufficient throughout a call. Use that saving only
as a favorable price. Skein's mid-call loss still rules out treating
the credit as verified availability.

We ran Compact on real, temporary Paired files, capturing selected
reads and new frames. After reopen we checked all 1,542 decisions
and 514 packs. Both access signatures matched [Tuck](tuck-replay.md).
The solver and alternative writer are offline test models. Neither
changes what committed, what the guard read or how it refused.

| Count | Initial fill | Dispersed updates |
|---|---:|---:|
| New decisions | 771 | 771 |
| Publications | 260 | 257 |
| New page versions | 3,837 | 12,591 |
| New logical homes | 336 | 614 |
| Distinct selected homes summed over observations | 3,509 | 13,235 |
| Base/target pairs checked | 9,578 | 34,183 |
| Actual pack reads / reads after credit | 3 / 3 | 4,626 / 1,170 |

The first interval includes fork, subscription and consumer ACK.
Its pending delivery gets a separate cold read observation. In the
second interval, 916 charged home reads still used versions written
in the first. A logical home is a Weft pair, not a tree level or
global revision. On split, only the inheriting successor has an
old base. Each new sibling and new root starts full.

## Why the costs can be separated by home

For each new version compare its canonical rows or links with
each of the last three versions of that same home. Either choose
a new full record, or keep the last selected full record and
replace its **one** differential. That base can survive at most
three local replacements. The fourth must start a new run. Give
the solver even the option of a differential no smaller than full.

* A leaf item copies only if its entire key and value match an item
  in the base. The ordinal can shift. Otherwise pay four length
  bytes and both strings.
* A link copies only if all its fields agree, including the child
  pin. A different child home or revision cannot become equal by
  choosing another slot: the encoded revision is explicit and the
  triples of slots belonging to different homes are disjoint.
  Even two updates that return to the same physical slot change the
  revision. In one valid history an unchanged child home and revision
  keep the same selected pin. The tests reject inconsistent pins.
* The digest, length and physical ID of a child can differ **between**
  alternative histories. What stays fixed is the equality relation
  **within** each history, and the encoded width of a pin. A literal
  link costs 68 B plus its two fences, including the 52 B pin.
  Never add the pin twice.

The comparison uses `id / 2` on the original Paired frames. The
[three-slot replay](pleat-layout.md) uses `id / 3` on its own
frames. Rewriting physical pins preserves the predicted length;
it does not make a stale link usable. All 43,761 candidate recipes
fit the slot, matched the predicted length and decoded against their
intended inputs. Replay separately checks the chosen pins bottom-up.

## One history, not a different base for every read

For a version `i`, let `Fᵢ` be its full compact frame length plus
one age byte. In a run beginning at `s`, pay `Fₛ` for its first
record. For `i > s`, pay `D(s,i) = 89 + recipe(s,i)`: envelope,
age, earlier full pin and the selected edit price. Every write
costs twice its length including readback. On each distinct cold
observation, `s` costs `Fₛ` to read, and `i > s` costs
`Fₛ + D(s,i)`. All reads precede the observation's writes. Healthy
readback may reuse the already checked immutable base.

The minimum cost through version `j` is the least of
`best[s] + cost(s..j)` over the last one to four versions, where
`best[s]` covers the prefix **before** `s`. Every legal history
ends in exactly one such run. After a full reset the earlier runs
cannot affect its price, so retaining the cheapest prefix suffices.
Charge reads to the interval where they occur, including those
after the interval that wrote the version. Store each minimizing
boundary and walk backwards to recover the choices. The calculation
is linear in the number of versions at this fixed cap.

This is narrower than the general storage/reconstruction graph in
[Bhattacherjee et al., §§2.1–2.2](https://www.vldb.org/pvldb/vol8/p1346-bhattacherjee.pdf).
Homes and order are given; there are no cross-home dictionaries,
multi-hop reads or coupled rounded-block choices. The minimum is
exact for this byte objective, not for arbitrary packing or latency.

## Which missing bytes change the answer?

The debug run below keeps 11,006,040 B of control and pack work
after the optimistic pack credit. Recompute the best **dispersed**
interval from a reachable fill for every row. Full records and
the 89 B differential prefix are paid in every row. Only the last
row is an actual decoder. The first reproduces the earlier
[free-recipe bound](pleat.md#can-better-renewal-decisions-remove-the-shortfall).

| Additional bytes charged per differential | Index B | Total B |
|---|---:|---:|
| None | 20,660,451 | 31,666,491 |
| Literal leaf rows only | 21,687,696 | 32,693,736 |
| New child pins only | 22,268,758 | 33,274,798 |
| Rows and new pins | 23,296,003 | 34,302,043 |
| Complete literal rows and links | 25,272,404 | 36,278,444 |
| Literals, 16 B header and one tag per target item | 25,978,479 | 36,984,519 |

The row-only and pin-only prices fit. Paying both together missed by
54,403 B in debug and 78,040 B in release. **That narrow miss is
not universal.** At this index price the other work may cost at
most 10,951,637 B. Serializing different random store IDs changes
pack and control lengths. Keep this comparison outside the fixed
verdict. This price omits fences, counts, levels and selectors.
Paying for complete literal items missed by 2,030,804 B before
any recipe tags. Dropping all tags and headers and reoptimizing
saved only 706,075 B relative to the actual recipe.

The full-wire minimizer wrote 3,817 full records and 8,774
differentials. Its 5,800,394 output bytes comprise:

| Output | Bytes |
|---|---:|
| Full records, including 614 fresh homes | 3,485,809 |
| Differential envelopes and base pins | 780,886 |
| Literal rows | 338,900 |
| Literal links, including 396,604 B of changed pins | 953,662 |
| Recipe headers and tags | 241,137 |

Cold input was 14,377,691 B, including 7,951,395 B for full bases
of differentials. Thus `14,377,691 + 2 × 5,800,394 + 11,006,040`
exceeds the entire 8 GB/s planning allocation at 180,100 decisions/s
by **2,736,879 B**. Even a perfect selector saved just 1,225,872 B
over the smaller-record rule at the same unrounded price. The
release unrounded minimum was 37,008,156 B.

### The guard still has to read the pack

In debug, the control read 24,685,854 B of prior packs. Charging
each distinct pack only once per observation reduces that line to
3,718,222 B. Other pack and control work, including readback, costs
7,287,818 B either way. With **no** pack credit the best schedule
costs 57,952,151 B; the index alone would have to fit in 2,273,968 B.
Even free recipes require 20,660,451 B of index traffic.

Conversely, holding the exact index and all other work fixed leaves
only `34,247,640 − 25,978,479 − 7,287,818 = 981,343 B` for all
4,626 predecessor checks, about **212 B per check**. That is an
allowance, not permission to stop reading after 212 B. Changing
the pack representation could also change the write and verification
terms; reprice them together.

Even with the pack credit, the earlier [pooling rule](pleat-replay.md)
prices the dispersed-first schedule at 49,766,488 B against
55,107,672 B for the smaller-record rule. It rounds selected input
by original publication and output by current publication to 4 KiB.
The unrounded optimum need not be optimal for that price.

## A boundary is a real state

Each row below is one complete debug schedule from genesis.
Minimize either interval first (breaking ties on the other), or
their sum (breaking ties on the first). The two cheapest individual
cells cannot coexist.

| Objective | Fill B | Dispersed B |
|---|---:|---:|
| Fill first | 9,227,079 | 37,402,301 |
| Dispersed first | 9,330,880 | 36,984,519 |
| Continuous minimum | 9,262,495 | 37,031,162 |

Adding independent minima gives 46,211,598 B, **82,059 B below**
the achievable 46,293,657 B minimum. A toy counterexample needs
only two ten-byte versions. A six-byte replacement makes initial
write/check work 32 instead of 40 B, but a subsequent cold read
costs 16 instead of 10 B. The two minima cannot be spliced.

The [enumerator](../../crates/reference/src/next/tree/pleat/price/twill/solver/tests.rs)
checked all three objectives on 98,304 small histories. For the
full trace, the [replay](../../crates/reference/src/next/tree/pleat/replay.rs)
takes only age choices and expected lengths and revisions from the
solver. Lookup and recovery still start at the selected roots.
All three schedules reproduced the original nodes and predicted
costs. The dispersed-first plan made 3,203 base renewals in existing
homes in the second interval. It ended with 1,781
live records (705,795 B) in 950 homes. Peak live plus staged bytes
reached 723,742 B, not counting unused slot space. Changed-set
restart checked at most 105 records and 71,030 B. These are separate
recovery probes, not a full audit. No publication exceeded the
eight-decision cap. Truncated records, lost bases, inconsistent
identities and impossible ages remain refusals.

The offline history and backpointers grow with observations; they
are not a proposed resident directory. The three-slot writer still
owes placement, safe retirement, format rollover, sync service,
operator control and concurrent duties. There is no SSD/EBS timing,
NVMe durability, S3/RustFS placement, power-cut test or production
qualification here. Reopen for a change in what must be recorded
or fetched and verified together, not a different date selector.
