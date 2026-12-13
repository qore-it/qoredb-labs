# Quorum 009: what must survive loss of a voting copy?

**Decision before implementation.** Can the [branch path](branches-008.md)
recover a published or possibly chosen update from an intersecting
survivor, not the old leader, and resume without scanning cold history?
Does detaching immutable data or participant evidence from the voting
log change the durable work enough to justify another dependency?

## Fixed profile

Three named voting processes, independent store directories on **one**
Linux filesystem. A trusted proposer, crash-stop or message omission,
one potentially undecided slot, unique increasing leadership terms,
explicitly selected routes. Only a configured replica may count once.
Do not count co-located votes as distinct failure domains. A logical
directory loss on one device is not a device, site or network test.
Assume honest peers, sync-honoring surviving storage, no malicious
forgery, no silent rollback of a voter's promises and no clocks for
safety. Run on disposable generated histories only.

Each voter holds the same initialized domain identity, its own durable
promises and accepted record, an ordered committed prefix and a local
serving copy using Batch and the fixed Roots layout. No current data,
policy, order, receipt, or decisions supplied by the test controller
on recovery. All commands include the original actor and typed intent.
Validate against the closed predecessor before accepting; no committed
response or external visibility for tentative work. A command must
deterministically reproduce its recorded effects. A replay or a rejected
request must not allocate another logical position.

- **Complete**: put the entire command in the ordered durable acceptance.
- **Detached**: the voter records decision metadata and content addresses;
  persist all affected immutable payload parts before accepting.
- **Participant**: store local decisions with those parts, including
  enough agreement and ordinal information to reconstruct the original
  operation. Accept a compact binding. Check completeness, not merely
  the presence of some participant.

All have the same branch projection, overlap rights, placement and
failure semantics. Let `H` denote per-command metadata, `V` payload
and `D` address/proof overhead. On two accepting voters, complete costs
at least `2(H+V)` before framing. Detaching moves `2V` off the ordered
store but adds `2D` unless something else can be reused. Repeating H
at two participants adds a further `2H` for that operation. Charge
application, read freshness, recovery and replacement in all arms.
Parallel replicas cost the slowest required durable path, not their
sum in latency or their maximum in stored bytes.

## Safety, progress and repair

Any two of three must intersect any previous two. Require durable
higher promises from a majority before takeover. Install any missing
closed prefix with its original identity and verify the chain. Repropose
the highest accepted value of the next slot, if any, before allowing
new work. Never infer an abort from silence. Return success only after
durable majority acceptance **and** a majority learning/applying the
same decision. Require post-invocation current-term majority evidence
for client reads including old cuts: an old policy must not leak.
Count safe refusal separately from progress. No quorum service when
only one voter is available.

Recovery may follow at most **eight** missing decisions, including
an adopted tail; no domain scan. Distinguish that work from explicit
full replacement of a lost copy. Test the latter at a quiescent
barrier, with the two surviving voters agreeing, the former proposer
fenced, and a checked fresh copy installed before re-enrolment.
Require stale-generation messages to fail. This is a trusted, offline
replacement profile, **not** online membership change. Charge image
transfer and elapsed interruption. A blank disk is not a voter.

## Frozen cases and budgets

Cross all three arms, 0 or 16 additional earlier commits, permanent
loss of a publisher store or a payload volume, and two interruption
points: majority accepted before notification of the outcome, or
majority applied before the client receives its ACK. **24 cells**.
Rotate arm order. One measured release comparison. Test correctness
first and preserve timing misses as data.

1. Seed a parent and writable siblings from a fixed cut. Include the
   nonmatching insert that reverses rank, private divergence, a
   correction and branch-scoped deletion. Pin a reader and a feed.
   Save a pre-policy projection. Leave one voter behind.
2. With the other two, advance current restrictions, including logical
   erasure. Interrupt a joint write at the selected point and remove
   one voting copy's specified storage. Do not put it back. Test a
   minority read and write and a delayed earlier-term writer. Challenge
   an older projection without rolling back the voter's durable promises.
3. Use exactly the two survivors. Require service, an unchanged receipt
   on exact retry, changed-intent refusal, preservation of policy,
   branch, rank, version, temporal, page and feed answers, and a new
   successful write before replacement. Reconcile with independent
   logical replay. After repair take a donor away and repeat with the
   replacement in the required majority.
4. Test at least one alternative minority acceptance, conflicting
   same-term requests, missing payload, incorrect binding, gaps and
   unqualified replacement. Do not grant failover by consulting an
   intact original copy or any stale application cache.

Require zero wrong answers or stale admissions. Report accepted and
applied work, traffic and durable bytes by placement, takeover/catch-up
depth, offline copy bytes and service interruption. Allow 2 s for
takeover, 250 ms per healthy hot write, 15 s and 256 MiB of transfer
for explicit replacement per cell. Synthetic budgets only. No timing
rerolls. Stop if a required prefix is unknowable, progress depends on
the lost copy, or an improvement only moves work. No deployment,
multi-PB or novelty claim.
