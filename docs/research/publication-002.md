# Can a domain keep publishing without a former owner?

**Yes, if the surviving system can recover the prior decision and fence
the old publisher. Expiry alone is insufficient.** In this finite model
a surviving participant can hold the evidence instead of a central
per-transaction service. That moves the witness; it does not remove it.
Keep closed batches as the comparison baseline, not a chosen production
protocol. [Renewal 003](renewal-003.md) then tested replacement of a
physical history unit; the [campaign](../campaign.md) tracks the current decision.

## The smallest counterexample

A and B own different data. W is an independent durable journal. A has
the right to publish in epoch 1. Two requests, red and blue, both read
the **same empty range** and propose inserts at different keys in it.
Whichever commits first makes the other ineligible. Both intents and
payloads are prepared and known. In the cross-owner case the winning
transaction must also update a secondary key at B, atomically.

Consider these histories after A is partitioned and its right has
definitely expired. No client carrying an earlier receipt is reachable.

| What actually happened at A | What B and W see if only A knows the choice | Required prefix before B's later writes |
|---|---|---|
| Neither committed | Same two proposals, no decision | Neither in this protocol |
| Red was acknowledged | Same | Red |
| Blue was acknowledged | Same | Blue |

The **last two rows alone** suffice. Omitting both drops a completed
transaction. Choosing either is wrong in one world. Publishing both
violates the predicate. Publishing B first and filling a hole later
violates real-time order and changes an exposed feed prefix. Waiting
forever is safe refusal, not progress. This argument does not depend
on treating an unanswered request as aborted. Neither prediction based
on surviving inputs nor a perfect expiry clock can distinguish the worlds.

The actual requirement is **distinguishable recoverable history**, not
a particular server, one extra message per transaction or a global scan.
Where two legal decisions require different prefixes, the evidence
reachable by a successor must distinguish them. A deterministic choice
already forced by durable inputs could qualify as such evidence. It
would still have to establish completeness, order, eligibility and a
fence against an old publisher choosing differently.

## What ran

[Frozen protocol](publication-protocol.md) · [Rust model](../../crates/engine/tests/publication_rights.rs)
· [independent verifier](../../tools/publication-evidence.nu)

Use a known active directory and two epochs. Stage the two alternatives;
the old decision is absent, red or blue. For each winner also lose or
deliver the ACK. Repeat for a single-owner and a cross-owner mutation.
After the possible ACK, B receives two unrelated requests together: a put
and a delete. A remains missing throughout. The successor receives only
surviving journals and the expiry state, not the winner or old ACK flag.

| Protocol | Old decision, before ACK | B publishes while A is missing | Durable appends for B's two writes | New decision bytes written at W |
|---|---|---:|---:|---:|
| Each | W, per decision | 10/10 | 2 | 40 |
| Batch | W, ordered group | 10/10 | 1 | 23 |
| Mirror | B, under A's expiring right | 10/10 after expiry | 1 | 23 if no old decision; 43 otherwise |
| Private control | A alone | 0/10 even after expiry | 0 | 0, blocked |

For each shape, grouping the five histories by the **reachable bytes**
produced three classes for each progressing design: no winner, red and
blue. Delivery and loss of the same ACK require the same durable outcome.
The private design produced just one class; it cannot tell even the
two delivered outcomes apart. The ten blocks are a deliberate negative
control, not ten separate proofs of impossibility.

### Critical path and recovery accounting

- **Before partition:** one decided request writes a 20-byte model
  frame. A contacts W in Each and Batch or B in Mirror. B is already a
  participant in the joint case and an additional destination in the
  left-only case. Private writes only at A. If there was no decision,
  none writes a decision frame. The two prepared alternatives are
  identical across worlds within each shape, not sufficient evidence.
- **After partition:** the sequential Each driver issues two ordered
  durable calls to W; Batch issues one. Both can serialize a delayed
  epoch-1 append against the first epoch-2 append there without
  consulting A. Mirror must additionally wait for the old right to
  expire, read B's local sealed state and include it in the conditional
  call to W. There is no extra remote owner to poll. The wait is a
  dependency, not a measured time. In this model the inspection of W
  and the conditional write are one service operation, not two RPCs.
- **Bytes:** 17 per frame plus 3 per request. The optional 20-byte
  import in Mirror copies the old decision into W; it is not a new
  transaction. A pointer to an independently recoverable immutable
  object could replace those bytes with a different access obligation.
  Do not generalize the encoding ratio to real records.
- **Reopen:** before takeover, inspect W, plus B's local journal on
  the mirror path. After takeover W alone reconstructs the prefix.
  Reopen examined at most three decisions: at most three frames for
  Each or two for the grouped paths. The separate cap control refused
  a pair with one slot left and still replayed an exact retry at eight.
  No checkpoint or product limit changed.

The model assumes an authoritative conditional-append service, reliable
expiry for the lease paths, and complete journals or explicit loss.
The witness and mirror are logical destinations. The counted calls are
not lower bounds on physical network rounds. Directory installation,
initial grants, staging and durability of payloads, discovery, quorum
internals, failure detection, authentication and actual replication I/O
are not priced. In particular a silent rollback to an older *valid*
journal is outside this model. No inference about availability when the
required decision source also fails, or about production scalability.

### Failure and restart controls

All **140 modeled restarts** from progressing runs recovered the exact
prefix and retried B's writes without duplication. Each has six restart
points per history (0, 1 or 2 durable writes and every delivered prefix);
Batch and Mirror have four each (0 or 2 durable writes). An ACK can be
lost after the group closes. Reopening a partial delivery must not split
that group. The checks also cover:

- Both orders of a delayed epoch-1 proposal and takeover/expiry
  (32 cases), including returning a previously durable receipt after
  transition. Late stale proposals could not alter the prefix.
- Revalidation of the other claimant against the recovered range,
  conflicting intent for a used request ID, cross-owner atomicity, a
  private fork from the original cut, and refusal of a stale restore
  after the delete.
- Unavailable required journals, truncated frames, position gaps,
  backwards epochs and competing authorities. A failed second member
  left the mirror import unpublished. After a successful import the
  prior mirror was no longer needed to replay its receipt.

These are enumerated transitions on byte images, not process, device
or distributed failures. The verifier reconstructs frame bytes, receipt
positions, restart coverage, costs and visible equivalence classes
independently of the Rust decoder. The other controls are Rust tests.

## Comparison and decision

The relevant controls already separate revocation from tail discovery.
[Delos](https://www.usenix.org/conference/osdi20/presentation/balakrishnan)
seals a log segment and discovers its tail on reconfiguration.
[Scalog](https://www.usenix.org/conference/nsdi20/presentation/ding)
orders cuts and finalization without requiring every writer to keep
responding. [Chubby](https://static.usenix.org/events/osdi06/tech/full_papers/burrows/burrows_html/)
illustrates rejecting stale generations at the resource.
[Flexible Paxos](https://arxiv.org/abs/1608.06696) distinguishes
cross-phase intersection from requiring every pair of quorums to
intersect. A single prepared vote is not a commit certificate. These
are comparisons, not proofs that the toy journal implements those systems.

**Pivot.** No tested safe alternative eliminated an ordered durability
dependency relative to Batch. This does not require a central sequencer
or one synchronous operation per record. Reopen if a new protocol
changes what survivors can know *before exposure* and saves a necessary
dependency under the same failure model. Don't tune lease duration or
weaken the feed to rescue the private approach.

## Reproduce

From the project environment, in Nushell:

```nu
let work = (^mktemp -d /tmp/opencode/qoredb-publication.XXXXXX | str trim)
cargo test -p qoredb --locked --offline --test publication_rights -- --nocapture --test-threads=1 o> ($work | path join model.log)
nu tools/publication-evidence.nu ($work | path join model.log) ($work | path join cases.ndjson)
cargo build -p qoredb-goals --locked --offline --bin qoredb-goals
target/debug/qoredb-goals record-design --archive ($work | path join designs) --decision docs/research/publication-002.json --plan docs/research/publication-protocol.md --evidence ($work | path join cases.ndjson)
```

The [design note](publication-002.json) binds the protocol and sorted
case file. It is a non-promoting observation, not joint qualification.
