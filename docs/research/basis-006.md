# Can surviving views reconstruct the exact order?

**Yes for some combinations, but not from local order alone.** We can
now generate sets of facts that would suffice to distinguish the required
answers of a finite experiment. That is different from picking one
architecture, assuming its dependencies exist and optimizing it.

The [whole-system comparison](architecture-frontier.md) keeps four
families open. The [protocol](basis-protocol.md) tests one requirement
they share: recovering the order already exposed to users. No physical
format, replication protocol or product default changed.

## A counterexample you can check by hand

Seed two keys L and R. A writes L, C writes R and X deletes both in
one transaction. Leave the seed out of the notation:

| Published order | L history | R history | Last writers | L positions | First receipt after seed |
|---|---|---|---|---|---|
| ACX | AX | CX | XX | 1, 3 | A |
| CAX | AX | CX | XX | 2, 3 | C |

Even if the surviving owners know every committed ID, the exact local
orders, final values and total count, they cannot tell which feed or
receipt to return. The snapshot just after the first write also differs.
In this fixture **208 of 261** distinct histories belonged to one of
68 such ambiguous lane pairs. The largest group contained six orders.

One bit per global slot saying whether L participates is sufficient
*given both complete streams*. Consume from L at marked slots; when
it is a joint transaction, require the same ID at the front of R and
consume it too. Fill unmarked slots from R. Reversing L and R works
as well. This reconstructed every word in both directions.

**Check the cut before decoding.** Give the ACX streams the CAX
position map. It consumes both streams cleanly and produces CAX.
This negative control shows why matching lengths, IDs and local checksums
do not certify a common publication. A replacement needs a protected
binding of domain, branch, generation, logical cut, interpretation and
exact inputs to the same closed decision. A hash of a plausible order
does not supply the missing authority.

## What actually ran

The [integration test](../../crates/engine/tests/history_basis.rs)
wrote **1,370 transactions including seeds** across 261 fresh local
stores. It compared the ordered feed, version identities, deletions,
point and range answers at pinned cuts, late effective-time selection
and reopened reads to an [independent oracle](../../crates/engine/tests/history_basis/oracle.rs).
After clean close and reopen, each original request returned its exact
receipt; altered intents were refused. The observed lane contents and
slots come from actual events in the reopened feed.

The [runner](../../tools/basis-evidence.nu) separately generated 120
adjudication orders × 16 choices of which single-key requests publish.
X always publishes. Several schedules imply the same committed word;
the store ran once per word, **not** once per possible schedule. For
each profile the [framework](distinctions.md) compared 473,940 pairs of
worlds requiring different words at the same public length. Only 55
different patterns of distinguishing observations were needed to express
these constraints. It tested all 1,024 subsets of ten candidate channels.

| Profile | Sets distinguishing every required pair | Inclusion-minimal sets |
|---|---:|---:|
| Offers determine schedule | 900 | 8 |
| Overlapping offers can be reordered before publication | 872 | 6 |
| Reordering plus any one channel unavailable | 476 | 11 |

The last number rises because more, larger combinations become minimal
when a smaller subset can fail. It does not mean loss improves the system.
A separate enumerator grouped observable tuples rather than solving
pair constraints. It matched all 25 minimal sets across the three inputs.

Two errors in the analysis are worth retaining. The first illustrative
pair swapped A and B, both on L. It is distinguishable; the protocol
records the correction and checks both pairs. The first independent
enumeration used an effective-time interpretation of `heads`. This is
not the last recorded writer. Correcting that input, not adjusting the
expected count, reconciled the searches. The two selectors must stay
separate in an automated experiment.

## What the search generated

- **Fixed order:** submission order plus a committed membership set
  works. Once admissible requests may be reordered, the same observations
  do not suffice. A sealed adjudication schedule is different evidence.
- **Flexible order:** either complete outcome tape works, as do a sealed
  schedule plus membership, a schedule plus both committed lanes, or
  both lanes plus either position map. Last-writer IDs appear in no
  minimal set. That does not make a head index useless for serving.
- **One loss:** two independent outcome tapes are the only two-channel
  solution. Eight other minimal sets contain one complete tape plus a
  different way to regenerate it. **Two contain no standalone tape**:
  a sealed schedule, membership, both committed lanes and either position
  map. Lose any one fact and at least one of two disjoint reconstructions
  remains. Merely adding a second position map cannot replace a lost
  lane's contents.

These last two combinations were not named controls. They are credible
*representations* because a decoder exists, not evidence for a cheaper
commit protocol. [Meld](https://www.microsoft.com/en-us/research/publication/optimistic-concurrency-control-by-melding-trees/)
already validates logged intentions in order. [Scalog](https://www.usenix.org/conference/nsdi20/presentation/ding)
separates placement and total order. [Taurus](https://arxiv.org/abs/2010.06760)
and [FuzzyLog](https://www.usenix.org/conference/osdi18/presentation/lockerman)
are important controls for parallel logs and partial order. Replaying a
legal dependency order is not enough if a different **particular** order
has already been observed.

### Does it save work?

Suppose each of `M` attempts costs `b` ID bits, `N` publish and `J` of
those touch both lanes. Ignore common payloads, directories and seals
for this first calculation. Two ordered outcome lists cost `2bN` bits.
Buying the five facts from scratch costs `b(M + N + J) + M + N` bits:
the schedule, two lanes with shared transactions named twice, a membership
bit per attempt and one participation bit per published position. The
extra cost is `b(M − N + J) + M + N`, strictly positive here.

If a protected schedule and both lanes are **already required**,
the marginal comparison changes. But a strong batch design can also
use that schedule, membership and map as its two encodings. Test the
physical dependency, not the number of named fields. Include compression,
correlated loss, write barriers, interpretation retention, regeneration
time and the cost of keeping an otherwise replaceable index authoritative.
No result here removes the recoverable witness of [Publication 002](publication-002.md).

## Decision: pivot to the shared physical assumption

Keep compact batched outcomes as the reference. Do not introduce a new
log format. Test a common-cut handoff under **actual independent process
failure** while transactions and a subscriber remain active. Compare a
protected outcome batch with participant evidence on the same durable
substrate. [Campaign](../campaign.md) gives the decision and stop rules.

The existing engine actually wrote the committed histories. The
independent channel placements, reordered offers and losses are modeled.
The test did not exercise distributed transactions, a power loss,
physical branching, ranked search, arbitrary rejected outcomes or a
representative multi-PB workload. All request bodies and the true
length are common inputs. Every available channel is assumed complete
and permitted at that cut. No inference about surviving silent rollback.

## Reproduce

In Nushell, in the project environment:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-basis.XXXXXX | str trim)
cargo build --locked --offline -p qoredb-goals --bin qoredb-goals
cargo test --locked --offline -p qoredb --test history_basis -- --test-threads=1 --nocapture o> ($w | path join engine.log)
let results = ($w | path join results)
nu tools/basis-evidence.nu ($w | path join engine.log) $results
target/debug/qoredb-goals synthesize --target ($results | path join loss-target.json) --channels ($results | path join loss-channels.json)
target/debug/qoredb-goals record-design --archive ($w | path join designs) --decision docs/research/basis-006.json --plan docs/research/basis-protocol.md --evidence ($results | path join basis.json)
```

The final artifact binds all three input pairs by digest. Only the last
command records an observation. It cannot promote a design.
