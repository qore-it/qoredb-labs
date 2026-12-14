# Splice 022 — can a genuinely late edit reuse earlier evidence?

Freeze before implementation. [Profile](splice-plan.json) SHA-256
`745bcecb91e9f8fcfedc3dc4ca1eb4f75aced3fc3c71c70d492638a2a25af0b6`.
One synthetic domain, no representative data or production claims.
Reuse the verified [Ingress 021](ingress-021.md) evidence and the
same [two-burst bound](prefix-tie.md). No new Ingress measurement.

## Architecture admission

The fastest live assembly in 021 took 28,322 ns before debit,
against 13,896 ns. A prior digest alone did not fix it. Change
the operation, **only when that is the caller's real intent**:
submit an edit of a pinned, complete version instead of a new
100,000-byte value. The edit and grant are late; neither the
edit nor its answer can be precomputed. Count changed input,
result bytes, earlier base and serving work separately. Never
count a byte copied from an old value as new application ingest.

Compare three authorities under the same ordering and protection:

- **Log:** ordered intent and replay against a protected immutable
  base, plus the same hot measured tree, acknowledgements and
  derived placement available to the challenger. Cold reconstruction
  is bounded to a single base and one command, not a delta chain.
- **Tree:** persist the new relative subtree records and reference
  retained extents directly. No implicit transitive pin or right to
  reuse. No need to replay the edit to read a protected root.
- **Image:** independent materialized body with a rebuilt index.
  If materialization is off-path, charge its work and require Log
  protection until installation; do not call an unfinished image
  independently recoverable. Include the immediate full copy floor.

Predict identical hot proof opportunity for Log and Tree. A fixed
absolute-offset index can invalidate the whole suffix after one
insert. Relative summaries should open only cut leaves. Small leaves
save late work but increase metadata; distant edits, cold lookups
and retirement can reverse the choice. At 4,096 bytes even a Shift
needs at least 11,744 ns for open bytes, rehash and binding before
tree and request costs at our rates. At 1,024 bytes the same floor
is 3,552 ns, but eight separate cut leaves already cost over 16 µs.
In the 2 PB raw case 190 the shared pool is already over budget by
105,763,043 B/s or 272,575,539 B/s with a throttled link. A cheaper
local edit does not grant extra cold capacity.

## Exact cover and test grid

Base length 100,000. Page sizes 256, 1,024, 4,096 and 16,384;
one short last leaf. Recursively split a list of leaves into
`floor(n/2)` on the left and the rest on the right. Use original
base coordinates, sorted distinct starts, no overlapping removals.
Offsets are zero-based, ranges half open. All five outputs have
the same length:

| Edit | Original range removed, literal length |
|---|---|
| Dot | `[4097,4098)` → 1 |
| Shift | insert 1 at 1; remove `[99999,100000)` |
| Scatter | replace 1 at `17+12500i` for `i=0…7` |
| Block | `[4096,8192)` → 4096 |
| Fresh | replace everything with 100,000 independently supplied bytes |

The pruned proof must reconstruct the exact old root. Stop at the
largest complete retained or discarded subtree without an interior
edit endpoint. Open a leaf if and only if it contains a strict
interior cut. Retain the ordered slice list; rescan only exposed
leaf fragments and inserted literals. When nothing is copied,
accept a separately supplied independent replacement with no base
read. A withdrawn, foreign, unpinned or missing base cannot be used
for an edit. Do not manufacture replacement bytes for that request.

Commit to **relative** length, first and last two bytes, all
overlapping `aba` occurrences and content. Use separate leaf and
inner hash domains and ordered children; cover the old root, the
exact request and the new root under the version binding. Include
actor, branch, object, tenant, generation, order, policy, retry and
predecessor in the authorization test. A digest from the claimant is
not a trusted base. Check against independent byte splicing, full
scans, short exhaustive splits and crossing matches. Attack a
validly rehashed different base, omitted or permuted evidence,
changed ranges, stale policy, cross-branch reuse, private output,
wrong posting and changed retry. Missing coverage is never a miss.

## Prices and measurement

Report the exact frontier, opened bytes, inherited bytes, output
parts and work. In the compact model, 48 B per opaque summary,
4 B length plus bytes per open leaf, 64 B per persistent tree node,
96 B request header plus 12 B per edit plus literal bytes. Each
new leaf hashes `ceil(bytes/2)+32+128` ns; each internal merge costs
128 ns. Include the old proof folds, new folds, request hashing at
the same leaf price, and 160 ns binding. Charge the slower of proof
fetch and command arrival, each 1 B/ns on independent paths, plus
one propagation of 0, 250, 1,000 or 5,000 ns. Serialize verification
within a site. Favor concurrent independent issuer and two owners
with pinned data, indexes and evidence already present. Report
their total work. Report `max(0,limit−time)` only with a separate
failure flag. Test each page size, not just one picked afterwards.

Run one rotating release CPU trial: one warmup then 31 generations
of every page/edit pair. Time three separate validations of the same
request against separately built bases. Include proof acquisition
from resident indexes, openings, hash, seam accounting, request and
result binding; record build work separately. Do not time the oracle
as a fast path. Save the sequence before analysis. Use the maximum
of the three durations as an optimistic parallel price, **not** a
measured network or dispatch time. Add the command bytes at 1 B/ns,
160 ns and the propagation separately; do not add another local
memory pass. Verify recorded results without remeasuring.

Keep Ingress's 32 µs common step before reserve, eight positions,
10 ms frames, release rules and deadlines. Reprice server schedules
including proof scratch, pending roots and the original body
reservations. Keep Mixed and Turn separate. Include every original
and transfer State calendar and the truly new body; count any denied
request as unserved. Timing is a substitution, not a workload mix.

## Lifetime and failure

Use independent stars of one base with 1, 8 or 64 direct children,
never a free unbounded lineage. Compare required retained bytes,
full reconstruction, a 4 KiB page crossing a shifted boundary,
renewal before losing a base, and explicit erasure. Price the
earlier tree at **every** site. Distinguish denial of access from
destruction of shared material. Report both hot memory and cold
bytes; no inferred compression ratio from a logical share.

Use the prior Array8 uniform, no-audit-credit ledger at 2 and 10 PB,
full and quarter-speed helper. Preserve all pre-existing charges in
a no-savings control. Also bound a favorable steady reuse case by
replacing only bulk cold representation bytes per original frame
with the amortized star cost. Keep all small payload, metadata,
hot conversion and audit/repair rules. Check both a single-packet
oracle and the extra packet traffic for a cold dependent lookup.
Price mandatory reads, local proof/index traffic, two-owner writes
and temporary replacement separately. Check the effect of retiring
and detaching every star versus none. This is a byte screen, not
evidence of a valid domain distribution or physical deployment.

On disk, exercise each authority with Shift and Scatter at 1,024 B.
Interrupt after preparation, one vote, both votes, or a reachable
unacknowledged reply. Lose one owner; interrupt re-protection and
lose the original survivor. No generator or expected-history input
on recovery. Verify the complete prior version and private fork,
the exact new version or unresolved outcome, ordered feed, exact
retry and posting before serving. Check current authorization after
withdrawal and restored stale backups. Reject a missing base for
dependent representations even if a cached result looks plausible.
Count physical work and replay separately. One host only.

**Stop** on any false exposure or negative, missed obligation,
unauthorized reuse or uncharged dependency. Reject universal speed
on any necessary miss. Prefer the simpler control on equivalence.
Compare a free per-case choice with the best fixed policy before
any learning; no training on generated labels. Keep the independent
durability, representative history and joint product gates open.
