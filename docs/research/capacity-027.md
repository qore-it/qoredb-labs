# Capacity 027 — when a timely reply hides overload

**Change two physical barriers, not the meaning of a commit.** At
80 ms between four-decision groups, grouped learner installation
plus a checked voter suffix met all 192 deadlines with reserve in
all six matched runs. At 60 ms all 192 replies were still timely,
but only **four** runs had reserve. At 50 ms none did. The stronger
configuration is a useful control, **not** a selected architecture.
Its repeatable 80 ms point offers 94,400 B/s, **0.0944%** of the
100 MB/s planning case.

[Protocol](capacity-protocol.md) · [profile](capacity-plan.json) ·
[matched trial](capacity-cross.md) · [run book](../reference.md#measure-capacity-and-replacement-together)
· [deployment arithmetic](capacity-economics.md) · [decision](capacity-027.json)

## A reproducible local service test

The [runner](../../crates/reference/src/capacity.rs) extends
[Domain 026](domain-026.md), not a new storage engine. It starts
one generated history, kills the publisher after acceptance at
position 9 and application at 10, exercises phantoms, conflicts,
read-only and retry outcomes, and seals the closed prefix at 24.
Keep a slow subscriber and old result cursors at 8. Add 32 groups
to make the second sealed start at 152. Each isolated cell restores
its exact input; the original and the comparison use the same seals.
These are **not** 150 independent domains or failure sites.

Retire voter zero and remove its directory. A lone donor must not
answer. Start the nonvoter 24 learned positions behind; this is not
the eight-position uncertainty bound. The original two voters now
certify groups of four in order. Every group writes 16 × 472 new
bytes, with one decision on a sibling. The first six groups on the
global timeline have repetitive values. Later input has higher
entropy. Depth therefore also changes the data distribution.

A separate producer schedules all arrivals without waiting for
ACKs. This is **open-loop demand**, not a claim that arbitrary client
choices can be computed in advance. Client preparation starts when
the service takes the offer. The service checks eight points, two
rankings, an effective range and the full two-key history in three-row
pages, and drains the parent feed at each cut. These foreground
reads share the serial loop with writes, not a second unmetered
query fleet. Repair and ledger audits run concurrently. No rate
change suppresses a request, truncates a page sequence or drops a
late result.

The local screen requires every scheduled-to-ACK time ≤40 ms and
all work finished by **N × period**, including repair and audit.
Reserve additionally limits each of serial foreground work, summed
copy-window wall time and the busiest audit lane to 80% of that
window. They overlap; do not sum them. Service latency begins at
dequeue. Nearest-rank p99 is the maximum at both 32 and 96 groups.
The rate after drain uses the larger of elapsed time and the offer
horizon. These thresholds test hypotheses; they are not owner SLOs.

## Native staircase

Six runs per row: two depths, three orders, 32 groups each. Latency
columns are the worst run's p99, not averages. **Intrinsic** counts
groups whose start-to-ACK alone exceeded 40 ms. Busy and fit count
runs meeting the occupancy test and the full reserved test respectively.

| Period ms | Offered B/s | Timely /192 | Intrinsic | Due→ACK ms | Start→ACK ms | Busy /6 | Fit /6 | Through drain B/s |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 200 | 37,760 | 166 | 26 | 65.19 | 65.10 | 6 | 0 | 37,760 |
| 125 | 60,416 | 192 | 0 | 39.05 | 38.96 | 6 | 6 | 60,416 |
| 80 | 94,400 | 184 | 5 | 122.12 | 87.91 | 6 | 3 | 94,400 |
| 60 | 125,866 | 178 | 4 | 58.36 | 48.86 | 0 | 0 | 112,803–124,938 |
| 50 | 151,040 | 83 | 3 | 199.99 | 41.20 | 0 | 0 | 115,583–130,239 |
| 40 | 188,800 | 24 | 9 | 523.89 | 93.01 | 0 | 0 | 116,926–130,642 |
| 30 | 251,733 | 9 | 6 | 784.33 | 53.53 | 0 | 0 | 116,520–131,757 |
| 20 | 377,600 | 7 | 32 | 1,303.27 | 61.73 | 0 | 0 | 101,324–131,499 |

**No continuous passing band.** Every 200 ms case missed despite
almost no queue. This is a measured timing reversal, not a claim
about the device's cause. All 125 ms cases passed. By the frozen
fallback rule the long runs were therefore 200 and 125 ms from the
short prefix: 79/96 and 96/96 timely respectively. Only the second
passed. Selecting just that point would hide the slow-rate failures.

**Repair bound first as demand rose.** The earlier mean model
suggested 47–48 ms for foreground and 52–53 ms for repair. At 60 ms
the measured means were 50.36 and 62.06 ms per offered group,
including the initial six windows in the latter. All six exceeded
48 ms on repair, four also on foreground. The busiest audit lane
averaged 0.23 ms/group. At 20 ms up to 19 later offers were already
due at dequeue. Up to 112 scheduled positions remained uninstalled
at the horizon, but at most 32 **acknowledged** positions were still
owed to the learner there. A service that falls behind cannot claim
low repair exposure merely because little work was accepted.

**History mattered.** Across short Native runs, initial depth 24
versus 152 changed the history page count from 312 to 774 per run.
Mean history work rose from 4.57 to 12.25 ms/group; all read work
rose from 15.76 to 23.80. Current ranking was 1.64 versus 1.65 ms.
At this scale the load-dependent increase is mainly the fully
consumed history, not evidence that large-corpus ranking is cheap.

The [schedule replay](../../tools/capacity-bill.nu) eliminates
scheduler gaps and holds other measured durations fixed. Copy jobs
still depend on the corresponding ACK. At 200 ms making either
reads or copy free rescued zero runs; free writes rescued six. At
60 ms even free writes rescued none; free copy rescued one. At 50 ms
no single deletion rescued any. These are conditional bounds, not
timings for a system without contention.

## Cross the two barriers

Freeze the [intervention](capacity-cross.md) **after** those findings.
Rotate the order of four arms per matched history. Repeat the 200,
80, 60 and 50 ms tests and a 96-group 125 ms challenge. **Control**
is a new Native execution. Do not substitute the faster of two
control samples: e.g. at 80 ms the original had three fits; the
matched control had four, with two occupancy misses.

- **Pack** still persists one checked learner ledger frontier per
  four records. Instead of then syncing the serving catalog once
  per position, it stages the ordered positions, verifies every cut
  and installs one catalog transaction. No advance is reported until
  that succeeds. An [interrupted barrier](../../crates/engine/src/quorum/live/tests/cohort.rs)
  left the learner unavailable; reopen replayed four positions.
- **Tail** uses the existing [checked suffix](serving-013.md). Complete
  commands and decisions are durable on a majority and the visible
  state is checked at ACK. Reads can see the four pending catalog
  positions under current policy. The two donors then flush in
  parallel, each recording four positions in one commit **before**
  the next offer starts. The measured cost includes that wait.
- **Both** enables both changes. Neither changes validation, quorum,
  reads, policy, transfer geometry or the admission limit.

Each entry below is **timely groups / reserved runs** out of 192 / 6.

| ms | Control | Pack | Tail | Both | Free choice: fits /6 |
|---:|---:|---:|---:|---:|---:|
| 200 | 176 / 0 | 178 / 1 | 192 / 6 | 191 / 5 | 6 |
| 80 | 161 / 4 | 180 / 4 | 192 / 4 | 192 / 6 | 6 |
| 60 | 142 / 0 | 179 / 2 | 161 / 0 | 192 / 4 | 4 |
| 50 | 63 / 0 | 146 / 0 | 146 / 0 | 175 / 0 | 0 |

All four long challenges passed, 96/96 each. At 200 ms Tail cut
the worst ACK from 69.80 to 30.72 ms, but mean foreground occupation
**rose** from 49.11 to 50.85 ms. Both had one 68.83 ms outlier.
At 60 ms Pack reduced learner installation per offered group from
50.43 to 16.06 ms shallow and 60.16 to 20.80 ms deep.

| At 60 ms, mean ms/group | Start→ACK | Read | Post-read flush | Foreground | Busiest voter | Repair | Of which install |
|---|---:|---:|---:|---:|---:|---:|---:|
| Control | 32.96 | 19.38 | — | 52.45 | 44.38 | 67.27 | 55.30 |
| Pack | 27.59 | 19.37 | — | 47.06 | 39.41 | 24.37 | 18.43 |
| Tail | 16.42 | 15.22 | 18.23 | 49.97 | 41.76 | 63.90 | 55.88 |
| Both | 15.01 | 15.35 | 16.75 | 47.21 | 39.00 | 28.88 | 22.18 |

Foreground includes orchestration and assertions; voter work overlaps
it. At 60 ms Both's two misses used 1.651 and 1.819 s of serial
work against 1.536 s reserved; the latter also drained past 1.920 s.
At 50 ms even its lightest run took 1,280,197,909 ns against
1,280,000,000. Do not count the near miss as a pass. In this arm
free reads *or* free writes now suffice in the schedule model for
all six at 50 ms; free repair no longer helps. That is a change
in the limiting constraint, not success at product scale.

## Does prediction help?

[Selection](../../tools/capacity-study.nu) credits a case only if
an actual complete run passed. Across 24 short cases, Control,
Pack, Tail and Both passed 4, 7, 10 and 15. A free chooser knowing
the realized timings passed **16**. It can choose lucky runs as
well as better designs. Its one additional success was at 200 ms,
where fixed Tail already passed every case.

Using only the first two repeats, rank arms by reserved passes,
then timely groups, then lower summed busiest-lane time, then
name. The fixed choice was Both. A rate-only table chose Tail at
200 ms and Both elsewhere. On repeat three **both rules and the
free chooser passed 6/8 with 256/256 timely replies**. No residual
fit advantage, no new trained selector. This is a holdout by
repeat, not a different organization's authorized workload.

## What was checked

The [independent verifier](../../tools/capacity-evidence.nu)
reconciled 150 cells, 5,184 timed groups, 4,068 timely groups and
39,149,568 newly supplied bytes **summed across executions**, not
one growing store. Three distinct lengths from the same genesis
ended at 160, 288 and 416 positions: 242,117, 483,781 and 725,445
retained bytes. [Independent replay](../../tools/capacity-oracle.nu)
recomputed point, rank, range, history and stream transcripts for
each distinct workload. Every repeated history and answer matched.

The learner had to reach the exact head before promotion. Require
a new write with a donor offline, resume the pinned pages and
subscriber, reject the old term, deny and regrant, block and restore
branch access, and erase. Reopen all 150 final packages privately.
Restore checks include 15 branch/cut examinations per package, direct
retries and [rebuilding the opaque transactions](../../crates/reference/src/capacity/retry.rs)
from the sealed starting authority. **20,736/20,736** timed retries
returned their original certified receipt and verdict without moving
the restored head. [53 negative checks](../../tools/capacity-controls.nu)
rejected changed inputs, billing and timing claims, missing work,
changed answers, invalid plans or paths and physical damage.

Promotion took 13.89–49.37 ms and capture 404–927 ms. A separate
verification pass measured 366–2,293 ms to verify and restore,
15–105 ms to open and 22–73 ms for the timed retries. Restores
were not isolated performance trials. The peak ledger audit lag
was 109 physical transactions. Live allocated bytes ranged from
11,468,800 to 32,182,272. These, file lengths, process I/O and
committed frame bytes are separate measures. The first Native build
retains the pre/post costs in the overall elapsed time; the crossed
build also records the untimed meter setup separately.

**Not qualified.** Linux/x86-64 on one Threadripper 7980X, XFS,
one failure domain, generated small keys and finite runs. No proof
of autonomous indefinite administration (G01), sustained production
throughput (G02), distributed serializability (G03), general branch
graphs (G04), cold temporal or ranked scale (G05–G07), independent
subscriber fleets (G08) or affordable production operations (G09).
Logical erasure is not physical destruction. No cross-zone power-loss
claim. [Representative evidence](../baseline-multipb.md) remains mandatory.

**Pivot.** Even the best observed mean across all arms was 38.918 ms
of foreground work versus 60,416 **ns** allowed at 100 MB/s with
reserve. Test how much independently prepared work a protected order
can safely cover, not another threshold on these same lanes. See
the [campaign](../campaign.md) for the recovery and client-turn test.

The [archived replay](../../tools/capacity-replay.nu) takes the
extracted evidence directory and a fresh directory, plus optional
`--bins`. It regenerates the bills, selection and fleet arithmetic,
repeats the controls and physically restores each package. It checks
the recorded clocks, not equality of fresh clock samples.

Evidence SHA-256 `4021dcb555e36e7c0c492d27e1c24b286612282f9997c92f7bb6e6adc0c68102`.
Non-promoting observation 28:
`observation-6b04e0f101b1b0d40dac34ff56b0cbdc943168910b158e9b28f5e1f0548f9c6a`.
