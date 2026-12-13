# Branches 008: freeze before building

**Decision.** Does a writable branch need its own maintained text
index, or can it share a frozen base plus private changes? Can a
causal choice per block beat both fixed policies? Use the [Batch
path](handoff-007.md), not a second database beside the publication
authority. Keep [all nine goals](../contract.md) and [query meaning](../query-semantics.md).
Use disposable generated histories. No training or qualification.

## What changes and what must not

Use immutable inverted blocks of eight possible keys. The branch
directory names blocks; fork by sharing the **old pinned** references,
not copying their contents. Update the directory, coverage and changed
blocks with the same durable decision as the underlying group. One
document transaction per group. Preserve domain, logical position,
ordinal, branch, event time and previous version through ownership change.
Keep the same indexed selection and actual owner fetches in each arm.

- **Delta**: a base block and at most one coalesced private override
  per block. A replacement masks its base even when it no longer
  matches. A tombstone is an override.
- **Roots**: maintain complete changed blocks by copy-on-write. Share
  untouched blocks and old roots; never rewrite every sibling.
- **Adaptive**: choose per changed block using only its own previous
  branch reads and observed divergence. No future hints. Lose volatile
  heat on restart, never the logical view. As in Delta, adopt the first
  block directly and collapse a fully shadowed base in every arm.

Let `B` be occupied slots after an update, `D` distinct slots in the
coalesced override and `R` subsequent reads of that block. Ignoring
common work, maintaining a full block costs `B-D` extra indexed rows
now and saves `R` extra block fetches later. Weighting a row by `w`
and a probe by `p`, a strict win needs `R p > (B-D) w`. Example: a
six-document block with one private key needs more than five reads
at equal prices. Adaptive uses the number of latest text searches
since the last update as its estimate, at equal prices, and chooses
Delta on a tie. Count real bytes and response time too: the model is
not a claim that a row and a probe cost the same.

## Correctness first

An exclusive publisher and two separately restartable local owners;
no media loss. Use a parent and two private siblings created from a
cut older than current. Keep an old reader and a subscriber. Compare
complete pages, positions, identities and scores to independent
selection and replay of the logical inputs, not another index.

- Begin with `red` and `red red ash ash`. The parent changes after
  the pin. On one fork add a fourteen-token nonmatch. For `N` visible
  live documents with total token count `L`, length `l`, and `f`
  occurrences, compare `4fL / (4fL + L + 3lN)` exactly, then ascending
  key and version identity. The first document must lose to the second
  on that fork only. For a conjunction require every distinct query
  term and sum its frequencies. Use lowercase ASCII whitespace tokens.
- Include private deletion, a write spanning both routes, a late
  correction, an effective-time tie broken by recorded position, a
  change to nonmatching text, a lost ACK and exact and altered retries.
  Have concurrent clients write sibling branches and challenge a stale
  same-branch writer. Move the left range during the history. Test
  pinned and current views with the original owner absent.
- Test latest, oldest, exact, history and effective-time selection,
  typed deletion and non-resurrection, single-row pages and complete
  feed transactions. A continuation cannot cross query or context.
  Challenge a gap in one branch's projection, restart, explicit repair
  and refusal to invent absence. Measure rebuild work separately from
  bounded publisher recovery. Never increase the eight-decision limit.
- Enforce current access and erasure restrictions even on old cuts,
  after restart and through the feed. Treat access revocation and an
  irreversible **logical** erasure fence separately. Do not claim
  physical purge, untrusted-client authentication or backup recall.

## Cost screen

One release comparison, rotating the order of the three arms over
eight profiles: **2 or 6** children, **1 or 6** distinct divergent
keys and **1 or 6** latest text searches per hot-branch update.
Seed six live documents in one block. Fork all children from that
same base. Use six updates on one child. Read the same term at the
resulting cut, with the full answer fitting a page. Check untouched
siblings. Account for setup and fork costs separately. Each arm
gets the same capabilities and fixture. No query-result memoization.

Record changed blocks and rows, postings, projection bytes and probes,
owner reads, durable frame growth, ACK and query time. Price the
observed rows and extra probes again with a probe worth four rows.
Rank neither raw elapsed times on a shared machine nor the number of
policies. Require zero wrong answers, no materialized block at fork,
no sibling writes, complete coverage at ACK, one changed block per
hot write, ≤2 block probes per latest single-block search, ≤250 ms
for each healthy measured write or search, and ≤4 MiB aggregate
additional stored frames in that measured window. These are synthetic
screens, not service targets. Keep a timing miss in evidence.

Stop on semantic error. Do not choose Adaptive unless it survives both
prices against the better fixed arm per profile without losing a
guarantee. No automatic policy promotion from this experiment. If a
common dependency dominates, test it instead of tuning the threshold.
