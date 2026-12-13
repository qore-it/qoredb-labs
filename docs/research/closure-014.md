# Does a chosen group need a second durable vote-log write before ACK?

**Not in this failure model.** Keep the complete, synced acceptance
on a majority. Tell the voters which value won and check that a
majority has applied it before replying. The voter can write the
resulting certificates with the **next** acceptance. If that write
never happens, the next leader must recover the last value as a
possibly chosen proposal. A vote alone is not a readable result.

[Frozen comparison](closure-protocol.md) · [model](../../tools/closure-model.nu)
· [implementation](../../crates/engine/src/quorum/replica/closure.rs)
· [driver](../../crates/engine/tests/closure.rs)
· [independent replay](../../tools/closure-evidence.nu)
· [decision](closure-014.json)

## What can the survivors tell?

Consider a proposal A at the next position. Lose voter 2 and the
proposer. With no learned record, these two histories look identical:

| History | Voter 0 | Voter 1 | Missing voter 2 | A chosen? |
|---|---|---|---|---|
| A reached just one voter | A | — | — | No |
| A reached two voters | A | — | A | Yes |

Discard A and the second history can lose an acknowledged result.
Serve from voter 0 alone and the first history can expose a value
that an intersecting election never chooses. Instead obtain fresh
durable promises, take the furthest consistent learned head and
re-propose the highest accepted ballot **at that head**, if any.
An unacknowledged operation can legitimately become chosen. An
`Unknown` response is neither commit nor abort.

The [finite model](../../tools/closure-model.nu) treats each proposal
as one value, regardless of its width. For one starting cut it checks
560 three-term schedules: 404 with a majority acceptance, 21 with
competing values visible at the final election. In 42, a chosen first
value is represented by only one visible vote and no visible later
acceptance. All six ways to see one vote on a surviving pair are
ambiguous. The model checks selection, not log repair or liveness.
The [real-store tests](../../crates/engine/src/quorum/tests/closure)
vary the widths and recover mixed durable frontiers too.

## What changed on a voter?

The feature is opt-in, under `quorum`. The default remains a
recorded decision. The three fixed voters, two required votes,
unique terms, complete ordered commands and post-invocation majority
read barrier are unchanged. The proposer contacts all eligible peers
and joins the round, not just the fastest two. Peers and proposer are
trusted, surviving storage honors sync and a vote cannot silently roll
back. These are the [Quorum 009 assumptions](quorum-protocol.md).

| Path | Before returning a vote | After majority acceptance | Before serving installation |
|---|---|---|---|
| Recorded | Log commands and acceptance | Persist certificates, then build the checked suffix | Nothing extra |
| Overlap | Same | Build the unexposed suffix concurrently with certificate persistence; join both | Nothing extra |
| Frontier | Protect complete commands in an independent local store, then log acceptance and any prior certificates | Hold this proof and build the suffix | Seal any outstanding proof |
| Carry | Log commands, acceptance and any prior certificates together | Hold this proof and build the suffix | Seal any outstanding proof |

**Three cuts matter.** After two accepted and learned groups of four,
Carry can have a serving catalog at 0, durable certificates through
4, and a checked readable head at 8. Voting for the second group
atomically writes the first proof and the new acceptance. At most one
learned proof is volatile. A fresh ninth position is refused before
voting while the worker is stalled. This study lets **all four**
arms fill eight positions, unlike [Serving 013](serving-013.md)'s
four-position fresh admission reserve. Its timings are not controls
for this comparison.

- A client read still needs two matching, learned, non-tentative
  heads in the current term. A read at an old position still uses
  current authorization. A learner may copy verified commands through
  the learned tip but cannot vote or serve. A generation switch forces
  the old voters to seal and install before enrolment.
- Losing the suffix replays only the certified prefix locally. The
  unresolved value needs election. Charge replay, remote catch-up and
  adoption together, including every position in a group. A voter
  too far behind cannot silently expand the eight-position budget;
  if fewer than two are eligible the election fails. This is **not**
  guaranteed availability for arbitrarily lagged survivors.
- A [Frontier body](../../crates/engine/src/quorum/protected.rs) is
  addressed by its predecessor-bound command digest, not its slot.
  Reaccepting identical data can reuse it; a rival at the same start
  cannot overwrite it. Unreferenced bodies are not votes even when
  present on all three stores. They still consume space. No orphan
  reclamation or physical erasure is inferred.

## Failure checks

For each cell the [process fixture](../../crates/engine/tests/closure/crash.rs)
first installed a write and an erasure. It then closed two groups
without a serving flush. Each group had a joint write, an invalidated
predicate, a later write at the same effective time and a read-only
result. In half the fixtures the network discarded all three replies
to the second learning round. The old proposer refused further work.
In the other half the client had the ACK and an extra position hit
backpressure.

Kill all three voter processes, remove voter 0's directory and restart
only 1 and 2. An isolated promise could not elect a leader. Recorded
and Overlap replayed eight positions; Carry and Frontier replayed four
and adopted four. The new majority fenced a delayed acceptance, returned
both sets of original outcomes, refused a changed intent, checked the
erasure and forked from the first write, not the end of the group.
The [crash verifier](../../tools/closure-crash.nu) reconstructs the
command and serving commitments from the known requests and fresh
domain ID, including the lost reply and the fork.

The unit tests also interrupt catalog installation **after** the
held proof is sealed. Service then fails closed until reopen and
replay. Other tests put a scalar against a four-position ballot in
both orders, remove the only voter that saw a losing proposal, and
leave one survivor with the first group certified and the other with
only its acceptance. The mixed pair must recover both groups within
the same eight positions. The replica never resolves a group as a
collection of independently chosen slots.

## One release comparison

**All 16 cells passed**, including all eight two-write controls.
Carry shortened the foreground wait. It did **not** consistently
reduce voter occupation. Keep it as a one-write reference alongside
Recorded; this is not a production selection.

Each cell offered 16 groups of four over two seconds. Offers arrived
at 125 ms intervals or in pairs every 250 ms, independently of
completion. Cross both schedules with a repeated or distinct target
key **within** the group. Rotate the four paths after each block.
Keep the same eight earlier decisions, interactive workload, branch,
policy change and suffix. After every pair, the maintenance worker
installed the eight positions on the voters and copied two consecutive
four-position windows to a nonvoter. It did not set the next deadline.

| Policy | Median close | Worst close | Worst scheduled-to-reply | Busiest voter per cell | Restart through election |
|---|---:|---:|---:|---:|---:|
| Recorded | 13.507 ms | 19.429 ms | 32.844 ms | 329–385 ms | 117–134 ms |
| Overlap | 13.703 ms | 20.088 ms | 32.598 ms | 310–388 ms | 118–139 ms |
| Frontier | 12.672 ms | 18.416 ms | 33.211 ms | 360–432 ms | 95–115 ms |
| Carry | 8.502 ms | 11.754 ms | 22.824 ms | 310–378 ms | 89–107 ms |

Close times measure the successful `certify` call, 64 per path.
Scheduled time also charges offer lateness, queueing, reads and any
admission retry. Maximum offer lateness was 719 µs. No timed release
group needed a pressure retry. All 256 groups finished foreground
checks and nonvoter copy before their respective deadlines. Of
1,024 timed decisions, 512 committed writes, 256 conflicted and 256
were read-only. The actual new value strings totaled just **338 or
386 bytes per cell** (169 or 193 B/s), not 1,000 bytes per decision.
This is a small latency and recovery test, not a saturation run.

The foreground worker occupied at most 271.187 ms of two seconds,
and the maintenance worker at most 739.882 ms. The largest interval
from group ACK to nonvoter copy completion was 197.956 ms. After
drain, retire voter 0, promote the verified learner, take donor 1
offline, elect again, retry 17 groups and extend the sibling branch.
The exclusive switch took 27.014–40.531 ms. Post-switch checks
compared 9,088 points, 8,336 ranked/history pages and 7,008 feed
pages across the 16 cells.

**Do not pool builds or runs.** Debug passed **0/16** operating
screens. All 16 missed maintenance headroom. Only 238 groups finished
foreground checks and 212 completed copying inside the two-second
windows. All eventually drained; the trace retains 13 pressure retries.
An earlier debug pilot stopped after 11 cases when two voter responses
exceeded the four-second IPC guard. The crash fixture now allows
30 seconds for disk-bearing replies without changing the two-second
takeover screen. That incomplete pilot is not a measurement. This
shared host also returned different timings for the unchanged Serving
workload. Neither the prior 3/12 nor this build's 7/12 Serving passes
are matched controls for Closure.

## What the missing wait cost

Each column below counts work **per cell** after setup. Voter counts
sum over three members. An authority commit is a store transaction,
not a syscall. The nonvoter writes its window and installed prefix
separately. All paths additionally made 24 serving catalog and 48
owner commits across the voters.

| Policy | Voter ledger + body commits | Nonvoter ledger + body commits | Voter authority frame growth | All four replicas, including serving frames |
|---|---:|---:|---:|---:|
| Recorded | 96 + 0 | 32 + 0 | 127,438–128,129 B | 791,073–804,542 B |
| Overlap | 96 + 0 | 32 + 0 | 128,139–128,545 B | 793,430–805,329 B |
| Frontier | 72 + 48 | 32 + 16 | 157,734–158,037 B | 835,867–847,851 B |
| Carry | 72 + 0 | 32 + 0 | 110,582–111,375 B | 774,856–787,956 B |

Carry removed all 48 synchronous learning commits, but **24 came
back as seals** before installation. The 24 other proofs rode on
subsequent votes. Each held proof cost 595 encoded bytes in the
timed phase. Peak buffered serving data was 29,997–30,558 B per
cell's largest buffer, separate from that proof. Frontier retained
41.6–42.6% more voter authority frame bytes than Carry in matched
cells, despite smaller main ledgers. Overlap covered about 91% of
its measured construction time with the learning write; it still
needed both commits. These are frame and serialized sizes, not heap
usage, device traffic or total provisioned capacity.

Against the faster of Recorded and Overlap **in each block**, Carry
cut summed close time by 34.0–39.9%. Against the less occupied of
those same two controls, its busiest voter saved 0.7% and 2.5% in
the steady cells but consumed 1.6% and 0.03% **more** in the burst
cells. Small differences in one run are not a stable ranking.
Occupation sums nonoverlapping peer service, locked donor work and
explicit flush time on one member, then takes the maximum member.
It includes waits under the lock, not client serialization, queueing
before acquiring it or the learner's own work. Do not add overlapping
timers. Carry's three voters spent a combined 587–709 ms flushing
per cell. Returning sooner did not eliminate that work.

## Why change architecture again?

The [planning calculation](../../tools/closure-analysis.nu) charges
every decision as if it delivered 1,000 useful bytes, **including
aborts**. At the [illustrative](architecture-frontier.md#conditions-for-calling-a-design-workable)
100 MB/s with 20% reserve, an exclusive resource gets 8 µs per
position. The smallest measured busiest-voter occupation was
4,837 µs per position. Even erase everything except acceptance:
the smallest per-cell maximum voter total for that phase was
88,327 µs over 16 groups, or 5,520 µs/group.

Holding that cost fixed would require **691 positions** per such
exclusive interval. Even granting eight at the cost of four leaves
690 µs per position. This is a conditional bound on this serial
design, **not** a recommendation to widen recovery or a physical
lower bound. An asynchronous wait need not occupy a voter, but
outstanding ambiguous decisions still consume the recovery budget.
Changing only the learning policy, or predicting which policy to
choose perfectly, cannot bridge this gap. Test a change to the
unit of exclusive service and recoverable uncertainty instead.

These histories used Linux processes and directories on one XFS
filesystem. The load test used in-process peer calls; the crash
fixtures used separate voter processes and local sockets. No
dedicated device, independent host failures, power-loss behavior,
representative domain, long-term audit cost or autonomous policy
was qualified. The [joint multi-PB requirements](../baseline-multipb.md)
still apply.

## Why these controls?

[MultiPaxos Made Complete](https://arxiv.org/html/2405.11183v1)
motivates separating acceptance, dissemination and recovery, not
claiming a new consensus result. [Paxos Quorum Reads](https://www.usenix.org/conference/hotstorage19/presentation/charapko)
highlights unresolved updates in a bare quorum read. Here reads
retain the existing leader barrier rather than adopting that paper's
read protocol. [BtrLog](https://arxiv.org/abs/2606.27051) (2026)
separates a low-latency durable quorum append from later archival.
This makes comparing a complete append to separately protected
bytes important: neither synchronous archiving nor a second ordered
commit should be presumed necessary. No paper's performance or proof
transfers to this experiment.

## How to reproduce

Use the project environment, generated histories and disposable local
storage. Disable core dumps. From the repository root:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-closure.XXXXXX | str trim)
cargo test --offline --locked -p qoredb --features quorum --lib -- --test-threads=1 quorum::tests::closure:: quorum::protected:: quorum::replica::publication::
^timeout -k 10s 1800s cargo test --offline --locked --release -p qoredb --features quorum --test closure o> ($w | path join run.log)
nu tools/closure-evidence.nu ($w | path join run.log) ($w | path join checked)
nu tools/closure-analysis.nu ($w | path join checked)
nu tools/closure-controls.nu ($w | path join run.log)
```

The planning model takes the preceding study's verified `costs.tsv`.
Use `--recorded` on the verifier only for the archived release trace.
The [timed-history verifier](../../tools/serving-history.nu)
rebuilds the command hashes, branch commitments, ordered verdicts,
positions and expected result counts; the Rust oracle checks actual
values, ranking and deliveries. Neither a consistent trace nor a hash
proves the identity of the machine that produced it.
