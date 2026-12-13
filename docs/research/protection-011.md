# Can a replacement keep up without slowing the offer clock?

**Yes at the admitted load on this fixture.** In all nine release
cases, the replacement installed all 64 scheduled transactions before
the four-second boundary. The survivors served the writes, branch
reads and subscriptions throughout. At **64 offers/s** the admission
rule accepted **16/s and refused 48/s**. It did not sustain 64 writes/s.

The continuously updated spare roughly halved the oldest protection
gap compared with periodically refreshing the base. Splitting the
command history between two parallel stores cut the central ledger's
growth but **increased total learner frame growth by 12.9–13.3%**.

[Frozen protocol](protection-protocol.md) · [model](../../tools/protection-model.nu)
· [driver](../../crates/engine/tests/protection.rs)
· [evidence check](../../tools/protection-evidence.nu) · [decision](protection-011.json)

## Price the starting copy

[Live 010](live-010.md) knew its starting base and did not submit the
next write until the corresponding repair step returned. Neither
assumption removes work in a running system. Here the starting cost
includes a fourth set of stores. Every path actually copies the eight
seed decisions and continues maintaining that history before loss.

For planning, take `H` retained payload bytes, 64 B of additional data
per 1,000 B, four maintained histories and growth of 100 MB/s. Write
`W = 1.064H` and `g = 106.4 MB/s`. The 30-day audit costs `4W / 30 days`.
Add a subscriber requiring `4g`, normal reads of 200 MB/s, daily
relocation of 0.1% of one copy and the ongoing `g` for the spare.
If the spare was `a` seconds behind before a 30 s outage, its missing
input is `(a + 30)g`. Catching up within 900 s from interruption needs
at least `g + (a + 30)g / 870` while installing. This is **not** the
entire repair obligation: restoring the fourth reserve also costs
the size of the lost placement divided by the refill deadline.

| Retained | Four-copy verification | Steady reads | Periodic, including 450 GB refill | Provision with 20% slack |
|---|---:|---:|---:|---:|
| 2 PB | 3.284 GB/s | 4.041 GB/s | 4.552 GB/s | 5.689 GB/s |
| 10 PB | 16.420 GB/s | 17.275 GB/s | 17.786 GB/s | 22.232 GB/s |

The modeled pre-loss gaps are 1 s for Follow and 60 s for the other
two, not the local test intervals. A 10 GB/s budget fails at 10 PB
even for verification alone. At 5 GB/s provisioned per PB the bounded
placement fits this read model. Replacing an entire copy in that same
deadline would instead need about **2.96 TB/s at 2 PB** or **14.8 TB/s
at 10 PB** with slack. These are conditional calculations, not a sizing
recommendation. They omit index and write costs, seeks, contention,
power and extra failure exposure. The test replaces one local voting
copy; it does **not** physically replenish a fourth reserve at PB scale.

The analogous periodic install budget at 100,000 decisions/s, including
catch-up and 20% slack, is **7.25 µs per decision** on any single
exclusive resource. Two equally loaded independent stores each get
14.5 µs; an ordered stage shared by both still gets 7.25 µs. These are
occupation budgets, not ACK deadlines. Replaying one command at a time
on the old fixture took a mean 12.382 **ms** across 52 measured calls.
That comparison motivates testing what can run independently; it does
not predict a production throughput.

## What was built

- The [reservation](../../crates/engine/src/quorum/live/budget.rs)
  spends decision and byte allowances separately for ingress and repair.
  The caller owns the monotonic epoch. Advancing drops unused credit;
  a duplicate or earlier epoch cannot refill it. A paced offer can
  use only credits released by that time. This is enforced admission
  in the experiment, not an automatic capacity estimator.
- Two different voters in the same term can certify a common **learned**
  interval of up to four decisions, even while a later vote is open.
  Neither a single donor nor an unchosen vote can close that interval.
  The window binds the learner identity, missing member, configuration,
  prior head and through head. A reopened learner can resume its
  persisted interval even if the donor term has since advanced.
- All arms verify the pieces and their chain before one
  [durable ledger update](../../crates/engine/src/quorum/replica/transfer.rs)
  containing all certificates and the advanced head. Inline copies
  include the complete commands there. The real branch projections
  are installed in order. Confirmation waits for the whole run. A
  stop just after the ledger update needs at most four replays; the
  existing eight-decision takeover limit is unchanged.
- [Striped](../../crates/engine/src/quorum/bands.rs) puts even and
  odd complete commands in two independently durable stores. It
  commits the affected stores concurrently and reads the rows back.
  Only the ledger's seal binds the volume identities, heights and
  contiguous endpoint. The claimed height is the transaction containing
  the **sealed endpoint**, not an arbitrary later physical write.
  Commands above the seal are not decisions. After promotion, new
  votes use the regular inline log; old commands still resolve through
  the two stores.

Tests stopped before and after sealing, reopened with unsealed rows,
retried a shorter prefix, rejected reordered and mixed input, checked
every promoted command against its donor, and removed a required
store under an intact projection. The shorter retry caught a subtle
case: one store could already contain later writes when no slot on
that store belonged to the new, shorter prefix. Counting its current
physical height would incorrectly bind unpublished data.

## Two clocks, one workload

Each of the nine release cells ran once. The producer uses absolute
deadlines, a bounded queue and nonblocking sends. It never waits for
an ACK or a copy. A separate worker receives up to four installs and
4 MiB per 125 ms epoch, with no saved grants. New work is capped at two
offers and 2 MiB per epoch. The 1 MiB charge per admission is a worst
case; actual requests are small. There is one foreground consumer,
not 64 independent concurrent transaction sessions.

| Profile | Timing | Offered / admitted / refused per cell | Worst scheduled-to-reply |
|---|---|---:|---:|
| Steady | 62.5 ms apart | 64 / 64 / 0 | 32.785 ms |
| Burst | Two together every 125 ms | 64 / 64 / 0 | 55.580 ms |
| Overload | 15.625 ms apart, one credit per 62.5 ms | 256 / 64 / 192 | 35.529 ms |

Latency starts at the planned instant, not dequeue. It includes
waiting, obtaining the base view, committing and, for the lost
response, election and retry. Completion also requires the subsequent
read and subscriber checks. The producer was at most 1.070 ms
late across the release traces. Foreground work occupied 33.1–35.3%
of the four seconds and maintenance 14.7–18.3%, including blocking
and checks. The clocks overlap; the percentages are not CPU utilization.

After 16 admitted operations, remove voter 0's directory and test
minority refusal. Suspend the learner for three grants, then reopen
it. The survivors change denial and erasure policy, both applied
responses for the joint write are lost, and a new leader recovers
the same receipt. Changed intent and delayed votes are refused.
The client continues rotating across three branches, writing both
routes, querying a late correction, ranking text and following from
refreshed subscriber cuts. Seven ACKs per release case occurred between
the observed learner close and restart attempt. This interruption was
a deliberate close/reopen, not a second process-kill experiment.

### Protection cost and lag

| Path | Copied before loss / owed at loss | Peak gap | Oldest ACK awaiting confirmation | Maintenance time | Learner frame growth |
|---|---:|---:|---:|---:|---:|
| Follow | 14 / 2 | 8 | 496.859–498.643 ms | 618–630 ms | 306,069–307,792 B |
| Periodic | 8 / 8 | 16–17 | 994.991–1,001.247 ms | 587–625 ms | 295,852–297,018 B |
| Striped | 8 / 8 | 17 | 996.946–1,004.856 ms | 703–732 ms | 335,104–335,299 B |

Counts exclude the common seed. Follow spent 117–125 ms on grants
completed before the loss, versus 58–71 ms for Periodic. It first
matched the acknowledged head after reopening about 0.80–0.84 s
from loss, versus 1.30–1.34 s for Periodic and 1.41–1.46 s for
Striped. Matching once is insufficient. All nine cases had at most
two outstanding at every one of the last eight observations and **zero
at four seconds**, before any drain. The final exclusive switch took
25.663–33.468 ms. The original donor was then offline. The new member
and voter 2 reproduced the joint receipt, answered old and current
views, and committed decision 73.

The gap counts client ACKs not yet confirmed by the nonvoter. It is
neither a count of lost transactions nor permission to elect a lagging
copy. For each ACK, measure until its first confirmed run or the
observation boundary; sample depth at each epoch end and at ACKs.
The maximum learner debt may exceed eight because it has no vote.
Switching still requires **zero** gap and no pending ballot.

Striped's ledger alone grew 12.9–14.0% less than Periodic's. The
additional 46,486–46,593 B on the two stores reversed that result.
All paths built 124 index blocks per measured history. The serving
projection accounted for 80.7–80.9% of Periodic's learner frame growth.
That is a byte share, **not** attribution of time. Follow cost 3.2–3.7%
more frames than Periodic. These are stored frames, not file allocation
or physical I/O. The verifier also separates copied commands and window
metadata, encoded peer messages including reads, pre-loss work and
initialization. The peer messages were in process; no network rate
or device isolation is inferred.

**Do not discard the misses.** All nine debug cells retained correct
history but failed their time and utilization screens. They completed
only 47–58 operations each by the deadline, 480 of 576 in total.
The final gap was still just one or two in those cases: a slower client
path can make repair look healthy by publishing less. Outstanding
requests were completed and checked, but not credited to the interval.

## Decision

Keep Periodic as the measured cost control and Follow for tighter
exposure limits. Do not tune the two-store layout on this evidence.
Neither the measured clocks nor the model establish multi-PB capacity.
The [campaign](../campaign.md) now asks what must remain on the
ordered transaction path, with real interactive reads and conflicts.

[LESS](https://www.usenix.org/conference/fast26/presentation/cheng)
and [DRBoost](https://www.usenix.org/conference/fast26/presentation/niu)
motivate charging actual repair accesses and degraded reads, not
only nominal bandwidth. These bands are **not** erasure coding.
[OceanBase Bacchus](https://www.vldb.org/pvldb/vol19/p4089-xu.pdf)
motivates separating protected base material from log replay.
[Taurus](https://www.vldb.org/pvldb/vol14/p189-xia.pdf) makes the
dependency requirement for parallel recovery explicit. Here command
storage, not transaction execution, runs in parallel.
[Concurrency Control as a Service](https://arxiv.org/html/2603.13897v1)
highlights the obligation to recover execution and validation after
separating them. No paper's throughput or safety result transfers.

## Reproduction

In the project environment with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-protection.XXXXXX | str trim)
nu tools/protection-model.nu
cargo test --locked --offline -p qoredb --features quorum --lib quorum:: -- --test-threads=1
^timeout -k 10s 1200s cargo test -p qoredb --features quorum --release --locked --offline --test protection o> ($w | path join run.log)
nu tools/protection-evidence.nu ($w | path join run.log) ($w | path join checked)
```

`--recorded` is only for the archived release run. The [independent
checker](../../tools/protection-chain.nu) reconstructs the command and
branch commitment chains, expected receipts and answer counts. The
Rust oracle compares the actual answers. Both are local evidence, not
authentication of a machine. One shared XFS filesystem, trusted peers,
generated data, logical erasure and a short, fixed load; no independent
machine failure, indefinite stability, general OLTP or autonomous
administration claim.
