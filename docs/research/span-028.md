# Span 028 — what did preparing the index buy?

**It bought faster recovery at one boundary, not a faster service.**
After a crash between learning and catalog sync, opening the two
survivors took **54.34 ms** on average with the prepared index versus
**112.04 ms** with the prepared log. On the longer mixed history
the index cost **21.1% more committed frame bytes**, and only 33/48
groups met the ACK deadline versus 48/48 for the log. Keep the
log and direct eight-position publication as controls.

[Frozen protocol](span-protocol.md) · [workload](span-plan.json) ·
[bound](span-bound.json) · [run](../reference.md#compare-protected-spans)
· [decision](span-028.json)

## What can share one order?

Start with three voting sites, a fenced term, one unavailable site
and at most eight uncertain or replayed logical positions. Even if
every position and index is prepared, two survivors might see **one
acceptance and one checked negative**. The lost site might hold the
second acceptance, or none. A single majority threshold covering
nine positions leaves a gap of nine, **not one**. Two *visible*
acceptances do not have this ambiguity.

The [independent calculation](../../tools/span-bound.nu) enumerates
all 12 survivor observations per threshold width (4, 8, 9, 32);
six are ambiguous in each. It also rechecks all 1,032 entries of
the three [release-space](release-space.md) layouts by outage unions.
The optimal graduated release rule can guarantee eight positions
on two of three sites, or eight with nine lanes grouped into three
site losses. Nine genuinely separate witnesses with at most one
missing could guarantee 32, **not** the same failure assumption.
The implemented majority is for up to eight positions, not the
graduated rule's higher all-responding bound.

| Useful B per position | Serial budget, four | Serial budget, eight | Positions needed if one step costs 12,065 µs |
|---:|---:|---:|---:|
| 1,888 | 60,416 ns | 120,832 ns | 799 |
| 1,000 | 32,000 ns | 64,000 ns | 1,509 |
| 500 | 16,000 ns | 32,000 ns | 3,017 |

These use 100 MB/s with 20% reserve. The last column prices the
lowest observed mean start-to-ACK of Capacity's combined arm as if
it were a serial step. A mean latency **is not** proof of that
dependency. The new test measures the interval between selecting
a prepared entry and the majority's applied response, in a service
that really does wait for it. A pipeline with a different causal
graph needs its own [bound](origin-015.md#what-if-the-log-is-fully-pipelined).

## Four executions of the same transactions

Use [Capacity's](capacity-027.md) Complete quorum, ordered validator,
branch histories, majority reads, checked suffix, grouped learner,
ledger audits and verified backup. Restore each trial to the **same**
sealed position 24. Retire member zero and remove its directory;
a single voter refuses to serve. A nonvoter starts 24 **learned**
positions behind. Those 24 are not uncertain decisions.

Offer pairs of four-position cohorts from an independent producer.
All eight requests have already been invoked at the **same** cut.
Each writes four fresh 472 B values; **15,104 B** useful per pair.
As in Capacity, the fourth and eighth positions are on private
siblings. Nothing here permits replacing an interactive client turn
with a prediction. The second cohort's base differs from Capacity;
this is not an isolated speedup comparison with the old arrival
process.

1. **Four:** commit two ordinary ordered cohorts. Record the first
   ACK and pay its serving flush before the second vote.
2. **Eight:** extend the [ordered planner](../../crates/engine/src/handoff/branches/tx/plan.rs)
   for one fresh window. Accept the complete commands and learn
   all eight in order. The ordinary `certify` limit remains four.
3. **Log:** prepare the whole order in private, including building
   the exact serving suffix. Replicate complete checked commands,
   store owner fragments and check all three local storage paths
   before voting. Keep the private index volatile. A compact
   conditional vote selects the prepared command chain.
4. **Span:** the same path also persists the covering catalog rows,
   parent, final state and ordered fragment hashes with owner B.
   The final learned certificate names that verified image. The
   index survives a crash before the ordinary catalog is installed.

The [leader](../../crates/engine/src/quorum/service/prepared.rs)
gets no authority from a successful `prepare_ordered`. The token
binds membership, term, parent, every intermediate head, mode and
the same image hash at each responding voter. On each
[replica](../../crates/engine/src/quorum/replica/prepared.rs),
the checked suffix is built off the readable publisher, then the
command transaction and two owner writes can run concurrently.
The serving rows are constructed **in order**; durable storage paths
are independent tasks, not independent failure domains. Neither
the rows nor the extra data alone constitute a vote.

After conditional acceptance on a majority, persist certificates
for the eight distinct positions and activate the private state.
Only after matching majority application can an ACK escape. The
ordinary ledger still persists a bounded vector of heads; small
wire messages do **not** make it a constant-size durable operation
at arbitrary width. A failed selection needs a new election.
Reopen of a learned Span verifies the command chain and retrieves
the index and referenced objects by digest, then installs the
catalog. It skips executing the eight commands, **not** reading
or verifying them. The full width remains charged to recovery.

Every arm reads all pages twice per pair: at the recorded cut
after four and at the current cut after eight. Check effective-time
ties, history, exact points, rankings and the parent stream. Install
both donor catalogs before taking another offer. After drain, promote
at equality, write with a donor offline, resume a stalled subscriber
and pinned pages, exercise policy withdrawal, regrant and erasure,
then capture a closed backup. The [verifier](../../crates/reference/src/capacity/retry.rs)
recreates the opaque input transactions and both preparation identities
on a disposable authority, checks every learned window against
four-position replay, and retries on each restored final quorum.

**An oracle error mattered.** The first Four trial stopped at cut
32 before completing a cell. For blind updates of the same key,
the scalar checker linked the second write to the client's old
read cut. Its predecessor must instead be the preceding committed
version. The [regression](../../crates/reference/src/capacity/span.rs)
writes one key eight times from one base and checks every link.
The fresh run retained the protocol and all 40 cells. Independent
Nu replay reproduced all mixed answer digests, including the
original Capacity transcripts. The commitment chains and the client
bases are checked separately. The older 150-cell evidence still
reconciles to its original digest.

## What fits?

All eight ACKs must arrive within 40 ms of the scheduled pair.
Drain by N periods and keep serial foreground, summed repair work
and the busiest audit lane each within 80% of that horizon. These
lanes overlap. Below: **timely pairs / reserved runs**, with 48
pairs and three runs per short row. The long row is **one** run
per arm at the same 100 ms rate.

| Period | Offered B/s | Four | Eight | Log | Span |
|---|---:|---:|---:|---:|---:|
| 160 ms | 94,400 | 21 / 0 | 48 / 3 | 47 / 2 | 47 / 2 |
| 100 ms | 151,040 | 23 / 0 | 47 / 2 | 48 / 3 | 48 / 3 |
| 60 ms | 251,733 | 3 / 0 | 48 / 0 | 46 / 0 | 16 / 0 |
| 100 ms long | 151,040 | 12 / 0 | 48 / 1 | 48 / 1 | 33 / 0 |

Out of **768 pairs**, 583 were timely; 4,996 of the 6,144 individual
positions were acknowledged in time counting Four's first replies.
17/40 runs passed the joint local screen. Eight met every 60 ms
deadline yet never had reserve at that spacing. Log's repeated
100 ms point is **0.15104%** of the separate 100 MB/s scenario.
Its 160 ms miss rules out claiming a continuous operating range.

Short runs, per pair, means over 144 arrivals per arm. Decision
includes the first flush for Four. Direct paths include command
planning in the decision column. The prepared paths pay it in
preparation. Foreground includes client setup, reads, final flush,
assertions and scheduling work. Message bytes are framed local
serialization counts, not a measured network.

| Arm | Prepare ms | Decision ms | Start→ACK ms | Reads ms | Foreground ms | Decision B | All writer B |
|---|---:|---:|---:|---:|---:|---:|---:|
| Four | — | 38.876 | 40.367 | 27.266 | 83.324 | 73,212 | 91,542 |
| Eight | — | 14.913 | 16.403 | 24.225 | 57.924 | 68,766 | 87,096 |
| Log | 15.456 | 7.950 | 24.879 | 24.230 | 57.990 | 3,722 | 88,262 |
| Span | 17.249 | 7.768 | 26.498 | 30.337 | 65.697 | 3,722 | 88,275 |

**Do not claim 95% less traffic.** Most bytes moved earlier.
The final serving flush averaged 17.17 ms for Eight, 8.76 ms
for Log and 8.74 ms for Span. Across both donors the Span image
alone averaged 171,191 serialized B per short pair. In the long
run Span spent 37.44 ms/pair on the two-key history versus 22.47
for Log. These are co-occurring costs, not a causal diagnosis
of the storage device or cache.

**Zero of 768** serial decision intervals fit 120,832 ns. The
fastest was Log at 4,155,700 ns, **34.4×** the budget. Even the
smallest observed busier-voter service within any decision was
3,910,251 ns. The former would need 276 useful positions if fully
serialized at that price. A free per-case selector could pass
6/9 short runs versus 5/9 for each of Eight, Log and Span.
No choice passed any 60 ms reserve case or the absolute budget.
Do not train on that one-run gap.

## Kill, lose a voter, re-elect

A separate [process challenge](../../crates/reference/src/span_fault.rs)
starts from one shared genesis through position 8. An authorized
read of sibling 2 returns `blue private west`. Only **after** that
response does the parent send one of two caller choices over a pipe.
This is an external turn before the batch, not an atomic read across
two principals. The resulting root transaction changes at position
14. A read-only result at 10, an absence read invalidated across
positions 12/13 and a rejected insert at 16 all have receipts but
no feed updates. The live extension is exactly 9, 11, 12, 14, 15.

For each mode × choice × boundary kill the publisher with SIGKILL.
On separate copies remove each whole voter directory, not just its
handle. Open only the two survivors. Each entry below averages
six survivor pairs; **open excludes election**.

| Killed after | Elected head | Log open / elect ms | Span open / elect ms | Required action |
|---|---:|---:|---:|---|
| Prepare | 8 | 35.66 / 14.19 | 35.79 / 9.38 | Refuse 9, no feed or retry; new vote required |
| Accept | 16 | 37.30 / 26.73 | 37.88 / 26.91 | Adopt the full accepted order on the surviving pair |
| Learn, before flush | 16 | 112.04 / 9.46 | 54.34 / 9.64 | Replay eight commands per Log voter; install eight from verified image per Span voter |

All 36 cases preserved the choice, every intermediate cut, historical
pages, current authorization and exact retries. A changed retry,
old-term acceptance and solo election were refused. Reopen again
and check the decided contents. The [physical replay](../../crates/reference/src/span_fault/verify.rs)
repeats each loss on another copy of the actual killed directories.
Tests also challenge partial learning, one surviving acceptance,
changed preparation keys, policy changes after staging, missing
images and attempts to stage a ninth position.

## What did the extra copy cost?

| Arm | Frames at 242,117 retained B | Frames at 725,445 retained B | Combined frame ratio |
|---|---:|---:|---:|
| Four | 4,697,994 | 14,426,170 | 19.40–19.89× |
| Eight | 4,609,992 | 14,164,566 | 19.04–19.53× |
| Log | 4,642,268 | 14,261,394 | 19.17–19.66× |
| Span | 5,558,840 | 17,263,663 | 22.96–23.80× |

These sum **three final members**, not three copies of this sum.
Only two donors hold the extra images: the promoted learner
materializes the normal view. Unchosen material is retained, not
reclaimed. Across the timed histories promotion took 14.01–21.34 ms
and package restore 364–563 ms. No independent device losses,
secure physical deletion or indefinite cleanup were demonstrated.

Stress the higher observed ratios using the same [fleet model](capacity-economics.md),
including one year of growth, one protected backup and the separate
cost of a lost site. The columns show Log → Span. The monthly line
is stored bytes **only**, not total deployment cost. No change of
currency, failure independence or authorization is assumed.

| Starting PB | Live PB at year end | Audit GB/s | Lost-site write GB/s | Storage M$/mo |
|---:|---:|---:|---:|---:|
| 2 | 101.31 → 122.64 | 39.09 → 47.32 | 55.84 → 67.59 | 3.77 → 4.57 |
| 10 | 258.58 → 313.02 | 99.76 → 120.76 | 142.52 → 172.52 | 9.63 → 11.66 |
| 50 | 1,044.94 → 1,264.91 | 403.14 → 488.01 | 575.91 → 697.15 | 38.93 → 47.12 |

This is not evidence that the small ratios persist at scale.
It preserves the earlier cold-routing and topology objections.
The [joint product gate](../baseline-multipb.md) is open for all
nine goals. Neither the synthetic execution nor the prices qualify
an architecture. The [campaign](../campaign.md) now requires a
change in decision persistence and a serving representation that
displaces work rather than adding another retained copy.

[Bound verification](../../tools/span-bound.nu) ·
[independent history](../../tools/span-oracle.nu) ·
[bills](../../tools/span-study.nu) · [survivor checks](../../tools/span-failures.nu)
· [80 negative checks](../../tools/span-controls.nu) ·
[archived replay](../../tools/span-replay.nu). The latter takes
the extracted evidence directory, a fresh destination and optional
`--bins`. It compares the original measurements, not new timings.

Evidence SHA-256 `e7c2a5db7ae006e977863ac16f85a7431d9f3589494db87a3392d921e2cc8cab`.
Non-promoting observation 29:
`observation-8ec61967292904ff903a1ed6f4175d98a77aed1f2fea9b0a5f3eba4eeb876f20`.
