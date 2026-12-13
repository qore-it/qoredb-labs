# Can a surviving pair publish after one voting copy is lost?

**Yes in this local, fixed-membership experiment.** In all 24 release
cases, two survivors recovered the interrupted operation, returned the
same receipt on retry and acknowledged a new write **before repair**.
After replacement, the new member and the lagging survivor served and
wrote again without the donor. The simplest complete-command log used
the fewest total stored frame bytes in every matched interruption.

The important limitation is different from [Handoff 007](handoff-007.md):
one directory was really removed, but all directories were on the
**same host and filesystem**. This is not independent drive, machine,
partition, region or power-loss evidence. Replacing the missing copy
required stopping service and copying a whole image. That is not a
workable default for multi-PB history.

[Frozen protocol](quorum-protocol.md) · [engine](../../crates/engine/src/quorum.rs)
· [scenario](../../crates/engine/tests/quorum/scenario.rs)
· [verifier](../../tools/quorum-evidence.nu) · [decision](quorum-009.json)

## What was replicated

One proposer and three independently restartable voting processes
communicate over Unix sockets. Each voter uses its own QoreDB stores.
Only the empty domain image is shared at bootstrap. The initialized
catalog preserves domain identity across physical placements. Every
voter executes the same [branch implementation](branches-008.md) with
maintained, shared roots. The serving copy stores its own fragments and
indexes in **addition** to the voting evidence in every arm.

| Arm | In the ordered acceptance | Before accepting |
|---|---|---|
| Complete | Predecessor and complete actor/request, including values | Validate against the closed predecessor |
| Detached | Request metadata, ordinal routing, operation tags and immutable references | Also stage the values on the affected lanes |
| Participant | Binding, contribution count and references | Also stage tickets carrying local effects, identity, original view and global ordinals |

The lanes are local to each voter. Splitting changes durable placement,
not the client request or the width of the peer proposal on the wire.
Complete and Detached can put a policy-only command directly in the
ledger. Participant stages a control ticket. Detached and Participant
can stage two lanes concurrently. All check the decoded intent against
the committed predecessor and next digest. A pointer with missing
bytes cannot substitute for the original operation.

### Authority and recovery

1. A proposer obtains persisted promises for a strictly higher term in
   the enrolled generation. Two distinct voters are required. The
   operator supplies unique terms; this is not a failure detector.
2. Among responders, find the furthest **learned** prefix. Require
   matching identities and commitments at equal positions. Transfer
   missing certified commands directly by position, checking predecessor
   continuity. A learned record is produced only after majority
   acceptance. For the single unresolved slot, repropose the highest
   accepted ballot from the promises; reject conflicting values of the
   same ballot. An isolated acceptance need not have been acknowledged.
3. Each voter validates, stages as needed, and atomically persists its
   acceptance. Two votes choose the value. The proposer then sends the
   decision, including the identities of two voters. Each learner
   resolves the required bytes, durably records the decision and applies
   it before reporting success. Require matching receipts from a
   majority before the client ACK. Uncertainty prevents new work on
   that proposer until a new election.
4. The applied commitment is stored in the same catalog update as
   the branch operation. Opening checks that commitment, position and
   policy against the ledger, replays a bounded suffix if needed and
   refuses inconsistent state. Neither the bare publisher nor the
   ordinary branch opener can serve a quorum catalog.
5. Every client read, including a historical one, first checks a
   majority for the same current term, exact learned head and no pending
   vote. A selected responder checks again before answering. No local
   read lease or unchecked follower read. An active session checks the
   quorum for writes and retries too.

Two of three always intersect, but that arithmetic is insufficient if
the intersecting voter forgets its vote. A process with missing required
storage is not reinitialized as a voter. A restored *projection* may
be behind the ledger; an undetected rollback of the ledger itself is
outside this profile. Old generation messages cannot vote after
replacement. Distinct placement labels are required, not proof of
physical independence. Peers are trusted; voter identifiers are not
cryptographic signatures and the peer API is not a client interface.

## The failure schedule

Each design ran with 0 and 16 earlier decisions, two loss types and
two interruption points. The proposer was paused and killed after
majority acceptance **or** after majority application but before ACK.
The interrupted write touched both lanes. We then killed the current
voters and permanently removed voter 0's ledger or its data directory.
The latter holds the serving payloads plus, for the split arms, their
separate authoritative parts. Complete still has its voting command
in the ledger. Even there, a member missing a required serving volume
is excluded rather than credited with a successful repair.

| Step | What must survive |
|---|---|
| Before loss | The parent changes after an old pin. Two children fork from that pin. One gets a rank-reversing nonmatch and a late correction; the other privately deletes and writes across both routes. |
| Policy challenge | Save voter 2's pre-denial projection. Commit denial, take 2 offline, replace only its projection with the older image. Voters 0 and 1 commit logical erasure and accept the joint write. |
| Takeover | Only voters 1 and 2 restart. Voter 2 first reapplies the missing local restriction. Its solo campaign cannot win. The pair recovers the erasure and the joint decision. The old term's captured vote is refused. |
| Client service | Exact retry returns position `cold + 10`, two effects. A changed request fails. A single reachable voter refuses a read and write. The pair restores the sibling's document at `cold + 11`. |
| Replacement | At a trusted offline barrier, check the two donors agree and have no unresolved vote. Back up, verify and restore one donor's stores into a fresh location. Check the learner and advance the generation. The replacement and voter 2, without donor 1, reject the delayed generation, reproduce the receipt and advance to `cold + 12`. |

One local replay plus two remaining decisions sufficed in every cell.
At the early interruption these were one learned catch-up and one
reproposed value. At the late interruption both were already learned.
The earlier 16 commits did not increase that depth. A separate control
refused an eight-slot remote gap **plus** a one-slot local replay.
The cap is not permission to lose a ninth decision; a member that far
behind cannot be used as the required second voter on this path.

The [answer checks](../../crates/engine/tests/quorum/answers.rs) use
the logical input [oracle](../../crates/engine/tests/branches/oracle.rs),
never as a source of repair bytes. Before and after replacement, they
checked parent and sibling views, pinned reads under current policy,
temporal selection, ordered pages, scores, private deletion and feed
continuation. The release comparisons covered **4,560 points, 2,004
query pages and 648 feed pages**, including 2,712 branch-visible
transaction deliveries. The erased and denied content stayed redacted.
This is logical exclusion, not physical purge of historical bytes.

## Measured cost

One release run per cell on shared local XFS. These are observed
ranges across the eight cells per arm. The 250 ms write gate is for
the largest of 11 successful, non-cold writes per cell. It does not
include the deliberately unanswered write or its retry.

| Arm | Takeover ms | Offline replacement ms | Largest healthy ACK per cell ms | Image transfer bytes |
|---|---:|---:|---:|---:|
| Complete | 53.63–75.81 | 189.79–217.58 | 29.79–39.57 | 618,496–1,200,128 |
| Detached | 66.50–83.07 | 272.40–295.94 | 40.25–47.90 | 860,160–1,400,832 |
| Participant | 69.90–96.64 | 276.37–297.88 | 40.70–49.75 | 917,504–1,499,136 |

All release cells met the timing and transfer screens. A separate debug
run retained a 277.832 ms Detached write as a miss (23/24). The
verifier checks the stated verdict rather than deleting misses.

Takeover starts **after** removal of the lost directory. It includes
restarting the surviving processes, evidence sampling, a refused
minority election and the successful election. It does not measure
failure detection. Replacement includes shutdown, reopening, offline
package creation, verification, restoration, re-enrolment, restart and
election. Transfer counts the length of each store image once, not
all physical I/O. There is no service during this replacement and no
claim of online reconfiguration or automated recovery from a crash
during the administrative change of generation.

### Did a smaller voting record help?

Incremental **stored frame bytes** for the interrupted write summed
over both current voters, measured from the counters before the call
to the interruption. Values were two highly compressible 768-byte
strings. These include internal encoding and compression, not index
allocation, sync traffic, or file lengths.

| Arm | At acceptance: ledger | At acceptance: detached bodies | At acceptance: total | After application: total including serving copies |
|---|---:|---:|---:|---:|
| Complete | 1,968–2,018 | 0 | 1,968–2,018 | 10,240–10,427 |
| Detached | 2,298–2,335 | 1,894–1,906 | 4,204–4,235 | 12,454–12,675 |
| Participant | 1,822–1,849 | 3,244–3,260 | 5,076–5,097 | 13,327–13,565 |

Participant shrank the voting ledger but **raised total stored frame
bytes by 29.6–30.2% after application** versus Complete in matched
cells. Detached raised them by 21.2–21.7%. The pre-compression picture
is different: the two serialized ledger requests at acceptance cost
5,570–5,594 B for Complete, 3,020–3,060 B for Detached and 2,222–2,236 B
for Participant. Moving the strings out added at least 3,468 B of
object text before even wrapping those objects in their store writes.
No general ordering for larger or incompressible data follows.

Each successful two-voter takeover used 11 peer calls for the early
case and eight for the late one, excluding the refused campaign.
Re-staging the same addressed parts did not grow the surviving
voter's body frames. Each audited read used two status exchanges
and one answer. All arms send the command for validation and voting;
moving its storage did not remove those exchanges. The harness counts
framed successful peer request/reply bytes, not client IPC or physical
network traffic. The implementation joins all routed requests and has
one in-flight slot. This is not a throughput benchmark.

## Controls and decision

The primary review checked [Flexible Paxos](https://arxiv.org/abs/1608.06696)
for cross-phase intersection, [protocol-aware recovery](https://www.usenix.org/conference/fast18/presentation/alagappan)
for storage faults and [quorum reads](https://www.usenix.org/conference/hotstorage19/presentation/charapko)
for why a bare follower poll is not enough. [LogDrive](https://www.usenix.org/conference/osdi26/presentation/vickers)
separates sequencing and durability. [Jetpack](https://www.usenix.org/conference/osdi26/presentation/tang)
highlights fast-path promises across view changes. The July 2026
[Gauss preprint](https://arxiv.org/abs/2602.09441) treats reconfiguration
separately from the inner consensus protocol. These motivated the
separate layout, takeover and replacement checks; no paper's guarantees
transfer to this implementation.

**Keep Complete as the experimental control.** [Live 010](live-010.md)
subsequently tested online catch-up rather than tuning the encoding.
The [campaign](../campaign.md) records the constraints. The 2 PB floor
alone would take 55.6 hours for a single full pass at 10 GB/s if that
many bytes actually had to move. Even perfect voting cannot make that
an acceptable foreground pause.

## Reproduce

From the project environment in Nushell, with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-quorum.XXXXXX | str trim)
cargo test -p qoredb --features quorum --lib quorum:: --offline --locked -- --test-threads=1
^timeout -k 10s 1200s cargo test -p qoredb --features quorum --release --test quorum --offline --locked o> ($w | path join run.log)
nu tools/quorum-evidence.nu ($w | path join run.log) ($w | path join checked)
```

The process harness deletes only its own disposable test copies.
Use `--recorded` with the archived release log only. It binds the
exact protocol and case bytes to the [design observation](quorum-009.json).
The verifier checks state transitions, structural counters, oracle
counts and budgets; it cannot authenticate a machine or certify a
deployment.
