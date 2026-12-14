# Select 024 — does the caller have to know the version before the read?

Freeze before implementation. [Profile](select-plan.json) SHA-256
`a6ae217901f69cb8dae88bb1e7ea56570dea4394be63d8a418d22cc6e463f51d`.
Use the [Edge 023](edge-023.md) archive and generated data only.
Preserve the [query contract](../query-semantics.md) and all nine
goals. No production selection, hot remeasurement or qualification.

## Admission

Edge's sealed depth-six service leaves **55,266,433 B/s** in raw
2 PB case 190 with the quarter helper, one seal and 512 B allocation.
An independent cold index fetch costs **507,031,250 B/s** at full
frequency. Even zero CPU cost does not fix that. A proof of an
ordinal's bytes does not prove that the ordinal was right.

Change what is known before the data request. There are 412 spare
bytes in the earlier 5,120 B slot. Try a 352 B authenticated local
time directory in the same record. Instead of selecting the exact
winner up front, select a **band of nine candidates** guaranteed
to contain the winner, or either band if no winner exists. Compare:

1. **Flat** — an independent full directory of logical versions
   naming their exact physical band/slot. Same sealed body access
   as the proposal; may decide absence or a tombstone in the index.
2. **Log** — a complete ordered history with the same band routing
   optimization. It may build and verify a derived index from the
   log, not scan it at query time. Use a different physical order.
3. **Switch** — immutable key-major bands with their map and
   complete temporal descriptors protected together. No command
   replay required for the selected read. Predict identical routing
   opportunities for Log; no novelty credit for a different name.
4. **Formula** — derive the band only under a validated dense
   regular schema. Check the premise against *every* row when
   admitting a run. Show a concrete wrong selection if assumed
   on nonconforming histories. Charge a fail-closed fallback.

Test first the routing assumption, not timing improvements to the
existing engine. Keep common hot publication, fresh bodies, turns,
the eight-position screen, real failure groups and both PB sizes.
No shared model, page or grant across organisations by assumption.

## Labelled history and exact selection

One security domain, 16 keys, four stars per key. Each star has
nine physical views of a protected base and direct children using
the earlier One shape. One immutable first band (positions 1…9),
then three alternative tails (10…18): main and two private forks
sharing the first nine positions. No private sibling in a shared
band. Each position has one atomic transaction covering **all**
16 keys. Use distinct stable version, branch, feed and physical
identities. A private local position never identifies a global cut.
Include a verified feed and compare entire transaction boundaries.
Make physical order irrelevant to version identity and answers.

For each visible prefix 0…18 and effective bound −1…64 select
the maximum `(effective, recorded-position)` at or before the bound,
among versions known at that cut. An effective tie goes to the
later recorded mutation. Before a fork, use its inherited history.
Recorded-as-of uses recorded positions alone. Test latest, oldest,
exact including unknown and sibling IDs, all/history with stable
pagination, effective and recorded changes, current key ranges,
and a bounded literal hit **after** selection. A point tombstone
stays Deleted and ordinary ranges omit it. A purged winning version
is NotRetained, never an older value. Refuse on incomplete coverage
and distinguish Unauthorized. Recheck the applicable grant on
release, including after installation and pinning.

Families use integer times. For zero-based key `k`, tail `b=0,1,2`
and local position `p` (use `b=0` on the common band):

| Shape | Effective time and placement |
|---|---|
| Clock | `3p`; dense keys and canonical ordinal. |
| Shuffle | Same times, noncanonical physical permutation and sparse key labels. |
| Reverse | `60−3p`. |
| Corrections | `((17p+11k+7b) mod 59)`; key 0 first nine times `30+p`, then at 10 insert time `2+b` into the old empty interval. |
| Ties | `5·((p+2k+b) mod 5)`. |
| Gaps | As Corrections, sparse keys; commit branch-scoped delete at 12 and restore at 15. Keep both in recorded history. |

An exact ID without a locator or `all` may need **both** bands.
Do not extend the one-read state-at result to such queries. Count
key-range, history and replay work explicitly. These are finite
semantic checks, not a ranked search benchmark.

## Reusable bound

For a fixed effective threshold and late prefix length, the winning
band can change from early to late **at most once**. Early versions
are fixed throughout the second band. A late winner remains at least
as good as the best early one. Mark a prefix with no eligible result
as unconstrained only if local selection will also return absence.
For every distinct event boundary, including the lower sentinel,
compute the interval of legal switching prefixes. A single code can
span consecutive boundaries only when these intervals intersect.

Minimize the number of constant-threshold segments. Emit a witness
and the first extension conflict per segment. Compare longest-prefix
greedy with a separate exhaustive partition on tiny inputs, including
ties and empty selection. Check the study's entire finite surface
against a direct scan of immutable facts, not against another copy
of the stored directory. Check off-grid thresholds and wrong-band
answers. Keep all valid adversarial cases even if they destroy the
promising result. Test an arbitrary permutation with the same point
content and replay positions as the key-major layout.

## Storage and interruption

Retain 25 aligned 4 KiB logical windows per body and a short tail.
Use the same 64-star six-level proof and 64 B outer guard as Edge.
Include the 352 B descriptor (64 B header and nine 32 B entries)
in each record, bind it to the star and the run, and authenticate
the routing directory separately under the admitted cut. Treat
untrusted routing fields as hints, not authority. Check every
record before activation. Validate all versions and windows after
reopen. For every point test on page 1 record actual data requests,
independent index fetches on a cold miss, and resident bytes.

Kill a real installer before publishing a complete table and again
at a complete but unselected generation. Test a withdrawal while
installing, stale backup, wrong run with intact bytes, two branch
tails with equal offsets, validly rehashed wrong selections, lost
or truncated rows and a changed retry/cursor context. Rebuild from
the verified log without an answer generator. Don't serve through a
gap. Demonstrate one selection from reconstructed surviving coded
records or explicitly retest the 019 loss equations on the new bytes.
Never confuse file reopens with independent media durability.

## Cost and stop

Use the [cost contract](select-cost.md). Price prior, resident,
fully cold and mixed availability on the same 48 original IDs and
all 64 prior transfer timings. Include sparse key identity, replay
map, proof roots, branch policy, hot and cold bytes, complete
build and repeated renewal. Keep the occupancy constraints and
the hypothetical 32 µs common step. Check a no-displacement case;
do not assume free updates to a mutable index.

Reject any wrong selection, invented absence, stale release, lost
history, hidden cold probe or unpriced requirement. Reject universal
feasibility on any necessary miss. Compare a free layout oracle
against the best fixed and validated arithmetic fallback before
training. No learning without a permitted signal and a plausible
joint operating point. A resident proof for a small known template
does not establish arbitrary temporal lookup or an unbounded history.
