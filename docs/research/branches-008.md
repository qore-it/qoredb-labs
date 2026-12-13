# Can writable branches and exact ranking share a moving history?

**Yes for this bounded profile.** A parent and two siblings remained
writable and isolated across restart and range movement. Their search,
point, history and feed results agreed with independent replay. Forking
copied **no posting blocks**. A fork did write its own directory,
ancestry, permission and transaction records.

Keep both fixed layouts. The adaptive choice did not beat the better
fixed layout in any of the eight profiles at either price. Do not
train or select a production policy from this fixture.

[Frozen protocol](branches-protocol.md) · [library](../../crates/engine/src/handoff/branches.rs)
· [process checks](../../crates/engine/tests/branches/scenario.rs)
· [decision](branches-008.json)

## What now runs

The opt-in `branches` feature builds on the [Handoff 007](handoff-007.md)
Batch path. Two owner processes store immutable fragments. The exclusive
publisher stages the documents and an operation marker, then atomically
commits the decision, request directory, branch-local time index,
projection blocks and checked directory. The unscoped publisher refuses
to open a branch catalog. The default store is unchanged.

One branch request is one decision. A document version is identified by
its domain, logical transaction position and mutation ordinal, not the
physical checkpoint. A write must still be based on that branch's head.
An unrelated sibling can commit first. A retry under current permissions
matches the actor and original request, not the current layout. Forks
can name an older, verified cut. Parent changes after that cut do not
enter the child, including on rebuild.

- **Delta** shares an immutable inverted block with at most one coalesced
  override. An override hides the old entry even when it is a deletion
  or the replacement no longer matches the query.
- **Roots** replaces just the affected eight-key blocks, not the whole
  branch. Older pins keep the old references.
- **Adaptive** chooses a full block when the previous number of latest
  branch searches exceeds the additional occupied rows it must write.
  It uses no future information. The counter is local to the branch
  and block, resets after a write and is not needed for correctness.
  All three adopt the first block directly and collapse a fully masked
  base. No query-result cache.

Latest ranked search intersects the normalized term postings and
adjusts cached corpus counts for overrides, deletion and current
restrictions. It ranks the selected corpus, then returns matching
versions in the requested key range. Scores use the [frozen formula](branches-protocol.md#correctness-first)
with integer cross-products and ties by key and version. Multiple
distinct terms mean conjunction; repeated query terms do not get
extra weight. An empty live document is not a tombstone.

Historical queries select versions **before** testing their text.
The effective-time path seeks each relevant lineage's time index at
its own frozen cut, breaking ties by recorded position. Exact reads
check membership in that lineage; no fallback. Unranked history pages
resume by key and catalog position. Cursors bind the caller, policy,
view, query and offset. A filtered feed page can be empty and still
have a continuation. `follow` starts a later, same-branch subscription
after the last drained cut.

## What the process tests challenged

1. Commit `red` and `red red ash ash`, pin, then replace the first
   document on the parent. Create both children from the older pin.
2. Insert a fourteen-token **nonmatch** on one child. Kill the publisher
   after durable closure but before ACK. Retry exactly, then change
   the intent and require refusal. The original top document won
   `20/31` to `40/69`. On just that child, the second won `152/207`
   to `76/104`. Neither matching document changed. Reusing old scores
   or ranking only the changed documents would have been wrong.
3. Suspend a search page and a subscriber. Begin the range move. Two
   clients concurrently write different siblings, including a private
   delete spanning both routes. Refuse a stale same-branch writer.
   Add a second correction at the same earlier effective time.
4. Kill the publisher after both storage fences and take the old
   owner offline. Resume the page and subscriber on the original cut,
   then follow new complete transactions. Restore the deleted document
   on one sibling without changing the other.
5. Withdraw one directory and restart. That branch's queries report a
   coverage gap; the other sibling remains readable. Repair by seeking
   the latest private version of each divergent key, sharing the
   original base. Both changed keys lived in different groups, so
   rebuild fetched **two groups**. A separate 68-update regression
   touching just one key needed one group. Explicit repair is not
   part of the open path.
6. Deny a key, revoke a branch, impose a global logical erasure fence
   on another key and restart. Reject a stale policy, unauthorized
   reads and a resurrection attempt. Under a fresh policy label at
   the old cut, ranked results exclude restricted data. Point and
   feed results retain identity and time with explicit redaction.

The [oracle](../../crates/engine/tests/branches/oracle.rs) uses the
submitted logical inputs in the observed serialization order, not
publisher indexes. It independently selects versions, scores and
sorts full corpora, and replays branch-visible transactions. In the
three release histories it checked 42 labelled views, **1,050 point
reads, 1,170 query pages and 336 feed pages**, including 210 empty
feed pages with a continuation. Each of 12 publisher recoveries
decoded just the last decision. No recovery silently rebuilt an index.

## What each layout cost

The cost run is separate from the fault schedule. Each six-document
block gets six hot updates, either to the same key or to six different
keys. After each update perform one or six complete latest searches.
Repeat with two and six children. Each shape ran once per layout on
shared local XFS, in rotating order. All 24 cells met the development
screens; the **144** update ACKs and **504** searches took at most
9.814 ms and 2.359 ms respectively. These are maxima on this fixture,
not SLOs, saturation estimates or a statistically established ordering.

Price an indexed row at one and an extra block probe at `p`. Subtract
the mandatory one probe per hot write and per search. A private delta
costs the **next writer** an extra probe too. The table reports work
units across all six updates, at `p = 1 / 4`. Both fan-outs gave the
same work counts.

| Divergent keys | Searches/update | Delta | Roots | Adaptive |
|---:|---:|---:|---:|---:|
| 1 | 1 | 17 / 50 | 36 / 36 | 17 / 50 |
| 1 | 6 | 47 / 170 | 36 / 36 | 38 / 59 |
| 6 | 1 | 31 / 61 | 36 / 36 | 31 / 61 |
| 6 | 6 | 56 / 161 | 36 / 36 | 38 / 59 |

Frequent searches favored complete blocks. One search per update
favored sparse overrides only at the lower probe price. Adaptive
matched Delta on light reads. On heavy reads it first created an
override and then switched, paying more than Roots throughout the
six-step window in aggregate.

| Per six-write window | Delta | Roots | Adaptive |
|---|---:|---:|---:|
| Indexed rows | 6–21 | 36 | 6–31 |
| Serialized posting block bytes | 1,182–3,160 | 4,368–4,753 | 1,182–4,222 |
| Stored frame growth across all three stores | 18,393–19,069 B | 18,820–19,170 B | 18,434–19,148 B |

Block bytes are not the storage bill. Roots wrote 1.50–3.70× as
many block bytes as Delta, but total frame growth was only 0.24–2.65%
higher in matched cells. Two forks cost 3,954–3,971 additional frame
bytes and six cost 11,973–12,079, excluded from the hot window.
These are internal frame counters, not allocated space, network traffic
or energy. Random store IDs and compression affect lengths.

All three plans fetched **1,064 owner fragments each** across their
eight cells. Each complete answer requested six versions, fetched once
per contributing group; this fixture puts its documents and marker on
opposite owners. A better choice of posting block cannot remove that
shared cost. The count does not establish it as the latency bottleneck.

**Post-run sensitivity, not the decision rule.** Enumerating all 64
six-write layout schedules gives an optimistic floor. With six distinct
keys, one read and `p = 1`, a mixed schedule costs 24 versus 31 for the
best fixed arm. At `p = 4` its best possible advantage over Roots is
one unit, lost on charging a subsequent probe for a leftover delta.
No robust learning opportunity was demonstrated.

## Bounds and research controls

[BranchBenchV2](https://arxiv.org/abs/2612.09305) (December 2026
preprint) motivates charging ordinary operations separately from
branch creation. [Chronos](https://arxiv.org/abs/2609.14889) and
[Lakebase](https://www.vldb.org/pvldb/vol19/p4385-pandis.pdf) motivate
sharing and lineage controls. [Temporal indexing](https://doi.org/10.1145/3749164)
and [time-travel ranking](https://arxiv.org/abs/2411.04051) distinguish
temporal filtering from reproducing scores. None supplies our verdict.

This prototype has 255 application keys, up to seven distinct changes
per decision, at most 32 ancestors and 64 items per page. Latest
search still visits the branch directory's blocks. Historical text
selection and reranking are bounded to 512 fetched groups per query
and can refuse; ranked pages recompute the selected ordering. Fork
metadata grows with the number of blocks and ancestors. Feed filtering
still examines the domain stream. The publisher serializes closure;
there is no general merge, physical purge, replica protocol, online
reclamation, or qualification across organizations.

Actor IDs come from a trusted caller. Branch ownership gates access;
the parent can delegate a fork. Key restrictions apply across branches.
Erasure here is an irreversible **read and write restriction**, not
physical removal of bytes from old frames, indexes or backups. Reopen
requires an external minimum policy revision to reject an old restore.
The tests cover process death with surviving storage. [Quorum 009](quorum-009.md)
subsequently tested loss of one local copy. See the [campaign](../campaign.md)
for the current decision.

## Reproduce

In the project environment, with core dumps disabled, from the root:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-branches.XXXXXX | str trim)
cargo test --locked --offline -p qoredb --features branches --lib handoff::branches
^timeout -k 10s 600s cargo test --release --locked --offline -p qoredb --features branches --test branches o> ($w | path join run.log)
nu tools/branches-evidence.nu ($w | path join run.log) ($w | path join checked)
```

The [verifier](../../tools/branches-evidence.nu) checks workload
identity, the semantic counters, scores, block encodings, probes,
fetches, thresholds and costs. It retains genuine timing misses. The
`--recorded` option checks both digests from the [decision](branches-008.json)
and is only for the archived release log. Fresh runs have new IDs,
interleavings and timings. This is a non-promoting observation.
