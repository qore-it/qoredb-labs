# Can the same event have two direct addresses?

**Keep separate decision and entity indexes as controls. Stop the
crossed layout as a solution to one-contact recovery.** A retry brings
its own input; an arbitrary reader does not. Those two problems need
different evidence. Neither a new hash function nor perfect prediction
of a *static* partition can put all the data at both addresses for free.

[Frozen comparison](crossbar-protocol.md) · [Replay](crossbar-replay.md) ·
[Earlier window-local lookup](resident-history.md)

## What is being routed?

Suppose a transaction updates the buyer, seller and inventory. Place
each event at the intersection of a request row and an entity column.
To recover the transaction, ask the row. To find the last inventory
version at any cut, ask the column. Ask the whole line in one wave,
without consulting an offset service. A bank here is an independently
contacted storage worker **within** a site, not an extra voter.

One can give the indexed append the identical rectangular placement.
This is not a novel index or a way around consensus. The useful test
is against *all* equally balanced placements, not just two bad ones.

### A lower bound with a precise escape clause

Take `M` request classes and `N` entity classes with one independent,
equal-sized payload at every intersection. Each of `p` banks has
`MN/p` payloads, with no coding or duplication. If bank `i` intersects
`aᵢ` rows and `bᵢ` columns, `aᵢ bᵢ ≥ MN/p`. For worst row and column
widths `R` and `C`, counting incidences gives

`MN · R C ≥ (Σ aᵢ)(Σ bᵢ) ≥ (Σ √(aᵢ bᵢ))² ≥ p MN`.

Thus **R C ≥ p**. This is a statement about *fixed sets of owners*:
the column includes all versions that could win at some pin. It is
**not** a lower bound on contacts for a single point with a trusted
per-cut directory. Such a directory can identify one winning body, or
know absence without fetching any. It must be constructed, maintained,
selected and made available. A hint with no coverage guarantee cannot
do that. Sparse support matters too: four diagonal events in four
banks give 1 × 1, not 2 × 2.

The [enumerator](../../crates/goals/tests/crossbar.rs) visited
`16! / ((4!)⁴ · 4!) = 2,627,625` balanced four-bank placements modulo
renaming. The only undominated widths were 1 × 4, 2 × 2 and 4 × 1.
**45** placements achieved 2 × 2. Square blocks attain the bound but
the width grows to 4, 8 and 16 at 16, 64 and 256 banks.

### Why not use the durability copies differently?

Put the rows at A and columns at B. Assume only those two of three
voters installed the records. After either is lost, the survivor can
still reconstruct every line with an ideal directory, but eight of
the sixteen line/loss combinations need four banks. This is the
failure cost behind [Replex](https://www.usenix.org/system/files/conference/atc16/atc16_paper-tai.pdf),
not evidence against different formats at different sites.

For **one fixed owner per line on each survivor**, distribute rows
and columns evenly. Only `1/p` of the intersections coincide. Even
sharing coincident bodies, the remaining `1 − 1/p` need two placements.
All 576 pairs of owner permutations at four banks duplicate 12 of 16
bodies. At 2 PB that would be 3.5 PB per site, **7 PB instead of
4 PB** across the two, before indexes or spare capacity. This is not
the space required for ordinary retries, nor a bound on compression,
content-dependent placement, alternate coding or a third paid copy.

## What changes when the caller brings the request?

The [ordinary store](../../crates/reference/tests/crossbar/history.rs)
committed 32 main transactions, forked at main@8 and interleaved
twelve private commits with the later main writes. Six conflicts and
two read-only decisions brought the total to **52 decisions, 133
events and 33,210 logical payload bytes**. The branches reuse IDs with
different inputs. Retries and changed submissions were checked before
and after reopening. These are generated data, not a field workload.

Materialize the same history at each shape. Write each event body
once, with local pointers by version, request and replay position.
At the request's home also store the guarded decision, private order
where applicable, conditions and a binding to the complete input,
base and owner. The ordinary store already
[binds request intent](../../crates/engine/src/commit/guarded.rs);
the change under test is **what has to be read together**.

* For a retry, compare the supplied input to the checked decision.
  No event body travels. A different owner, base, guard or mutation
  cannot substitute for the original. For full committed retrieval,
  reconstruct the original request from the guards and ordinal-ordered
  events, check the binding and compare to the submitted input.
* For a point, seek the predecessor of `(origin, key, through)` in
  each addressed bank. On a private branch include the parent only
  through the fork and check the private part separately. Multiple
  seeks to one bank count as one contact but pay for both paths.
  For replay from a sequence alone this design asks every bank and
  requires the complete, ordered transaction. An explicit position
  map could reduce that cost; the test supplies none.
* The [reader](../../crates/reference/tests/crossbar/routing.rs) knows
  a selected 899 B header including 441 B of root and slot data.
  Each bank returns the actual [file path proof](../../crates/reference/tests/crossbar/bank.rs)
  from the root to the leaf and just the requested bodies. The reader
  checks digests, search decisions, scope, coverage and assembly. It
  has no complete row map or oracle. Admission **assumes** correct
  construction, authorized visibility of the proof metadata, and
  freshness of the supplied root vector. The test derives the expected
  digest from its selected header. That is not an authority service.

| Rows × columns | Banks per point / outcome / full ID / replay | Banks containing committed events¹ | Decision–bank updates¹ | File bytes on one site |
|---|---|---:|---:|---:|
| 1 × 4 · by entity | 1 / 1 / 4 / 4 | 99 | 130 | 270,588 |
| 2 × 2 · crossed | 2 / 1 / 2 / 4 | 71 | 88 | 252,883 |
| 4 × 1 · by request | 4 / 1 / 1 / 4 | 44 | 52 | 235,804 |

¹ Sum of distinct banks per transaction, first for payload alone,
then including the decision for all 52 submissions. These are affected
owners, **not** counted durable operations. Even a free address oracle
would still have to obtain the 44 committed groups from 99, 71 or 44
payload contacts respectively. For a point the optimistic oracle needs
at most one body and can skip every miss. Do not confuse the sum for
many separate lookups with a bound on a batched scan.

Each layout matched 6,858 latest lookups at every cut, 474 exact
version probes, 74 outcome lookups, 74 full ID queries and 52 replay
positions. Of these 7,532 queries, 5,062 had no result. Positive
points included 14 tombstones and 425 inherited answers. Copying all
four files, rotating the physical slots and changing generation
preserved the answers and counts. The **45,192** checks across three
layouts and two generations used **105,376 logical bank contacts**.
There were also 206 changed-input refusals per layout and generation.
No concurrency, network, physical device latency or quorum install
was measured.

## Two ways an apparently valid answer was wrong

1. A current local proof for `r0/0001` returned main@18 in both
   multi-row shapes. Another bank had main@27. Omitting the latter
   produced a refusal, not a stale answer. A valid path is not a
   certificate of complete coverage.
2. Immediately before and after the final guarded read-only decision
   the two business feeds were identical: main@32, side@20. Even the
   placement generation was unchanged. The old root proved `rq/0036`
   absent on main; the new root returned `ReadOnly`. In each layout
   **one** bank root changed. A grant selected only by feed positions
   and placement would therefore permit a false negative. A decision
   cut must cover non-writing submissions as well.

The [fault checks](../../crates/reference/tests/crossbar/faults.rs)
also removed required negative replies, lost holders, swapped files,
truncated and changed proofs, mixed roots, crossed branch and store
IDs, and revoked permission. All **410** invalid or unavailable
attempts were refused, counted separately from normal service. This
is not an outage rate. Without an independent current fence a stale
header and its matching proof remain internally consistent. A
tombstone is not global erasure. The test does not cover private
metadata disclosure across permissions, revocation races or live repair.

## Absolute checks, not speed estimates

Using a lookup in place of a [predecessor transfer](resident-history.md)
has a **3,920 ns fixed CPU reservation**. At 2,000 ns per contact even
two parallel contacts exceed it before traversal. All multi-bank
lookups failed this necessary condition. For the entity layout the
largest point reply was 5,351 B, and the largest outcome reply was
2,570 B, excluding the 512 B allowance per contact. They passed only
that fixed CPU test, not a joint service check. Even these tiny files
took up to 17 and 9 logical reads respectively. They do not establish
the price of supplying selection, local reads, verification or ingress.
This is not a claim that every user point has the transfer deadline.

The [capacity calculation](../../crates/reference/tests/crossbar/scale.rs)
uses complete [eight-position windows](incremental-order.md#four-workloads)
to reach 2 decimal PB. Each successful write has four distinct
472-byte values. Let `E`, `D`, `W` count events, decisions and writes:

* At least `L = E + D + 2W` leaves are required. Request and position
  each need at least one fragment per write. A decision affects at
  least one bank. For `c` columns the upper bound on decision–bank
  updates is `D + (c−1)W`, including the home. The order of writes
  still has to be recoverable before acknowledgement.
* The test encoding needs at least 100 B per pointer and 240 B per
  internal node. The bound omits the separator **value** but counts
  the required `"split":` field name and punctuation. A four-bank rebuild
  with the depth cap removed needs at least `240(L−4) + 100(3E+D)`
  tree bytes. Add the logical payload and 64 B per intent digest.
  This excludes key values, leaf wrappers, other decision fields,
  branch retention, temporary space and any other indexes.

| Per site, four banks unless noted | Eight writes | Five writes |
|---|---:|---:|
| Decisions (trillions) | 1.059 | 1.695 |
| Maximum logical bank updates, by entity (trillions) | 4.237 | 4.873 |
| Minimum banks with current 32-level cap | 3,453 | 3,749 |
| Root pointers alone with that many banks | ≥345,300 B | ≥374,900 B |
| Minimum image if depth cap removed | 5.224 PB | 5.481 PB |
| Full seven-day replacement, one direction | ≥8.638 GB/s | ≥9.063 GB/s |
| One full pass in thirty days | ≥2.015 GB/s | ≥2.114 GB/s |

The actual format **cannot** hold this plan at four banks. Keeping
the cap and a flat root vector would exceed even the entire 65,536 B
hot allowance. Raising it instead needs at least 42 levels on the
longest path. Even the shortest path in the busiest tree has at least
40 internal nodes, or `40 × (240 + 4) = 9,760 B` with frame lengths,
before the leaf or any returned value. That already exceeds the
8,096 B one-contact ceiling at 16 GB/s; 14,096 B at 32 GB/s is not
ruled out by this inequality alone. These are conditional costs of
**this representation**, not general tree or database lower bounds.

## Decision

Keep the simpler indexed append, caller-verified retries and the
counterexamples. Do not tune the grid, train an address predictor or
turn this proof encoding into an engine. Owners can answer locally
only *after* someone has established what they must know. Test whether
the ordered decision stream itself can establish that coverage for
untouched owners without sending every decision to every bank. Include
the cost of the proof that **nothing** was omitted, even for an empty
range, a failed write or a branch that inherited its last version.
G06 and G07 still need separate, exact coverage; G08 cannot surrender
transaction boundaries. No G01–G09 service, candidate or release is
admitted by these results.
