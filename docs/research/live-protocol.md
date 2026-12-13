# Live 010 — can the third copy catch up while the pair serves?

Frozen before implementation. Generated history only. Keep the Complete
voting store and Batch/Roots branch semantics of [009](quorum-009.md).
Change the **placement and timing of reconstruction**, not the quorum,
visibility, retry contract, erasure rule or eight-decision takeover cap.

## Admission

The offline control makes outage proportional to all transferred bytes.
For missing bytes `D`, effective repair throughput `b` and new work
`g` in the same units, even perfect scheduling needs `D / (b - g)`
seconds if `b > g`. Otherwise adding bandwidth, restricting admission
or reducing new work is necessary. Distinguish network, installation
and proof capacity: the slowest governs. A 2 PB pass at 10 GB/s takes
55.6 hours idle, 111.1 at half-capacity growth and 555.6 at 90%.
At 10 PB multiply by five. Even 99% reuse leaves over 33 minutes at
2 PB with no updates. No predictor removes this inequality.

Make the final barrier independent of `D`. Move work into a
nonvoting fourth store set, a retained prefix, optional immutable
pieces, validation and concurrent donor load. Test the shared hard
assumption on real stores: a mixed old prefix and live suffix can
become a current voting copy **without recopying the prefix at the
barrier**. No foreground scan of history at pin or switch. Refuse a
nonconvergent reservation before starting it; do not refuse unrelated
foreground work. Accounting in the fixture is per bounded decision
and per encoded byte, not a forecast in decisions/s.

## Controls

Each path has the same pre-positioned, nonvoting domain base, retained
ordered commands, placement, two available donors and optional sparse
cache. Use the same per-piece verification, stop/resume boundary, local
reuse rights, transfer ceiling and foreground load. Do not donate a
free checkpoint to one arm. Charge the base, cache preparation and
retention separately. Take a logical snapshot by learned position;
never copy live database files. All serving state and voting evidence
must be installed before eligibility.

- **Snapshot**: transmit the pinned materialized branch catalog changes
  and referenced immutable serving objects as well as certified complete
  commands, reusing matching local pieces. Apply later commands as a tail.
- **Replay**: from the protected base regenerate serving state for every
  decision using the real branch implementation. Reuse the command
  inside a cached unit on a hit. This is the strong wire control.
- **Units**: reuse the verified materialized projection of cached
  decisions, regenerate missing projections from the same ordered
  outcomes as Replay. No higher bandwidth or extra donor. This splices
  two representations of a prefix; it is not a new consensus algorithm.

Prediction: with no hits Units reduces to Replay. With hits it could
remove some projection construction, not the remaining command bytes
or the verification dependency. Snapshot should send more on misses,
potentially saving reconstruction work. Measure bytes, applied work,
retained frames and time; no general timing ranking from one run.
Prefer the simpler replay control if a distinct benefit is not established.

## Failure and schedule

Same trusted non-Byzantine, synced local-directory profile as 009.
Three voters; permanent loss of voter 0; two intact survivors and
a protected nonvoter. One authorized, serialized replacement operator.
Uncloned stable storage; no rollback of votes, membership or sealed
base. Exclusively hold both old voters and the learner for the short
generation transition. Fence old authority durably, bind both voters
to one successor, and test interruption of the transition. Do not
claim general membership changes or progress through a second loss.

One measured release run. Cross 0/16 preinstalled cold decisions with
empty/alternate cache (relative positions 1,3,5,7) and the three arms,
rotating the initial Snapshot, Replay, Units order left after each
block. Twelve cells. Charge setup. Drop the lost directory permanently.
Use a learner process and real SIGKILL. Donor and client activity may
share a process. No mock application or repair from the answer oracle.

Use the seven pre-policy operations in 009: parent updates, two old
forks, rank reversal, private deletion and temporal correction. During
repair commit denial, erasure, a two-route write with a lost response,
sibling restoration and two further writes. Compare ranked and temporal
answers and ordered delivery against separate logical replay. Count
successful foreground commits, read and subscriber progress **before**
admission. Keep the old subscriber cut but refresh authorization.

| Repair interval | Installed through (relative) | Foreground through |
|---|---:|---:|
| Start | 0 | 7 |
| First | 1 | 8 |
| Interrupt after 2; serve during outage | 2 | 9 |
| Resume | 4 | 10 |
| Continue | 6 | 11 |
| Close snapshot | 7 | 11 |
| Follow while serving | 9 | 12 |
| Continue | 11 | 13 |
| Drain bounded tail | 13 | 13 |

Record actual outstanding decisions and age of the oldest missing
decision from loss or subsequent publication, including interrupted
time. A successful prefix is not credit for election. Check stale
cuts, changed bytes, reordered or mixed pieces, conflicting authority,
wrong placement, changed retries, delayed votes, stale reads, minority
and unfinished promotion. Require the exact receipt after losing the
response and again with donor 1 gone. Check current policy against
old views. The replacement and voter 2 must elect in the next
generation, serve and extend history with voter 1 unavailable.

## Stopping rule

Reject any safety or progress error. No increase to 009 takeover work.
At most two decisions per repair step, 1 MiB per encoded piece and
32 MiB total repair input per cell. Maximum instantaneous gap eight
decisions in this schedule. Screen each healthy foreground write at
250 ms, repair from loss through new election including foreground work
at 15 s, cutover (exclusive barrier through election) at 2 s, oldest
missing decision at 15 s. No bulk transfer or replay at the barrier.
Retain all misses; no reroll. Verify traces independently before
recording a non-promoting observation. Bounds are synthetic screens,
not production limits. No physical purge, failure independence,
multi-host availability, sustained rate or multi-PB claim.
