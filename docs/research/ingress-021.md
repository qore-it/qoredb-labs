# Ingress 021 — the log can compare at the owners too

**Keep the conditional ordered log. Stop tuning live dispatch on
this path.** Moving comparison from the issuer to two owners buys
two flights in the model. An equally capable log gets exactly the
same saving. On the test machine even the fastest live assembly,
**28,322 ns**, missed a **13,896 ns** prerequisite before network
delay or durable publication. Knowing a digest in advance did not
remove the owner work.

There is a different result when the content is **already verified
and retained**. In 13,888 calendar/price pairs, a free oracle allowed
to place any one object early never beat placing the first. That is
not a way to make a new client's bytes arrive early. It is a reason
to ask how much of an update is actually new, not to train a selector.

[Protocol](ingress-protocol.md) · [profile](ingress-plan.json) ·
[early placement test](ingress-advance.md) · [decision](ingress-021.json)

## What has to be true before release?

Keep [Prefix 020](prefix-020.md)'s strongest control: private execution
of known commands while closing a preceding group. No more than eight
uncertain positions. No external result or successor vote from private
work. No permission to replace the next client choice with a server
command. Both live owners must have the complete version and be ready
for the **same** irreversible step. That step still costs a hypothetical
32 µs before 20% reserve, including selection, proof exchange, durable
closure and matching application. It is not measured here.

Use the 48 original State calendars and 64 previously exercised
transfer calendars from [Mix 017](mix-017.md). Each 10 ms frame has
1 MB of useful payload, a separate 1 MB pending budget, small and bulk
reply limits of 1 and 8 ms, and an 8 µs first read after close.
The [two-burst constraint](prefix-tie.md) on State 190 permits only
13,896 ns of service for the 100,000-byte bulk prerequisite before
reserve. A late piece, a slow issuer, or a missing grant can each
defeat an otherwise affordable path.

We asked two questions of each [release graph](gate-space.md):
could **any** route bypass a mandatory fact, and how much one-way
propagation `L` could the fastest safe route tolerate? In the
[compiler](../../crates/goals/src/bin/ingress-paths.rs), each stripe
checks its pieces serially as they arrive, independently at the
issuer and both owners. A balanced tree combines adjacent results.
The last piece of the last stripe can be 1,000 ns late. Nothing
depends on a free issuer digest unless the origin contract supplies it.

With a 1 GB/s path per stripe, 8 stripes and 25 pieces each, a piece
is 500 bytes. At the assumed processing rate each update takes
282 ns, shorter than the input spacing. The last arrives at 12,500 ns.
Pay 282 to process it, 128 to finish, 384 for three levels of merges
and 160 to bind the result. Without skew:

| Before common closure | Service, ns | Largest integer L, ns | At L = 250, ns | Server fits / 48 |
|---|---:|---:|---:|---:|
| Serial issuer floor and both streamed owners | 50,160 + L | none | 50,410 | 42 |
| Joined: return both compact roots, send permission | 13,454 + 3L | 147 | 14,204 | 46 |
| Conditional Log | 13,454 + L | 442 | 13,704 | 48 |
| Local: compare the issuer root at each owner | 13,454 + L | 442 | 13,704 | 48 |
| Known: earlier identity only | 13,454 + L | 442 | 13,704 | 48 |
| Resident: earlier immutable, indexed copies | 352 + L | 13,544 | 602 | 48 |

Joined already overlaps the body scans. Its three flights are the
outbound stream, the two parallel returns, then the two parallel
permissions. Log and Local need only the outbound propagation before
the shared step. Known still needs both streamed owner results.
Resident includes reading three 64-byte summaries and the binding
charge. All these calculations favor the proposal: assume cut-through
duplication, independent resources and persistence work hidden during
assembly. None of those are consequences of the graph.

### Sensitivity and whole-system costs

| Stripes | Local ns at zero delay, 1 / 5 / 25 pieces | Local / Joined max L at 25 pieces | Active ns per site at 25 pieces | Reusable scratch B |
|---:|---:|---:|---:|---:|
| 4 | 38,076 / 28,076 / 26,076 | none / none | 54,096 | 1,152 |
| 8 | 19,454 / 14,454 / 13,454 | 442 / 147 | 58,320 | 2,688 |
| 16 | 10,207 / 7,707 / 7,207 | 6,689 / 2,229 | 66,768 | 5,760 |
| 32 | 5,648 / 4,398 / 4,148 | 9,748 / 3,249 | 84,064 | 11,904 |

Per-site active work sums update, finish and merge costs, **not**
elapsed time or final checks. More paths reduce the assumed latency
while increasing total work. At eight stripes a 1,000 ns final skew
alone makes Local miss: 46/48 schedules and 44/48 causal Fill
decisions fit at zero propagation. There is no universal eight-path
result. Nor does an eight-site storage layout establish a supply of
independent fast paths inside three processing sites.

Across `4 widths × 3 piece counts × 2 skews × 4 delays` per arm:

| Arm | All 48 server schedules | All 48 causal Fill | All 64 transfer schedules | All 64 transfer Fill |
|---|---:|---:|---:|---:|
| Serial | 0 | 0 | 96 | 0 |
| Joined | 36 | 36 | 96 | 94 |
| Log, Local, Known (each) | 48 | 48 | 96 | 96 |
| Resident, only when eligible | 96 | 96 | 96 | 96 |

The counts are finite grid cells, not probabilities. The best
original Mixed and Turn results are **40 and 32 of 48** even with
resident material. A client turn still requires the preceding result.
Keep the [earlier impossibility example](prefix-020.md#a-sharp-separation-on-the-same-burst).

The [resource join](../../crates/goals/src/bin/ingress-ledger/prices.rs)
charges 200,000 body bytes across the owners, plus two outgoing
proof messages or four for a round trip. Resident pays the body
transfer and earlier pin verification before activation. Known pays
prior issuance. Conservatively budget nine early objects, sequentially,
against the previous 10 ms frame: at most 437,805 ns for Known and
495,855 ns for Resident including reserve at these **modeled** rates.
Resident also needs up to 1.8 MB extra pinned owner payload. This
is additional storage, not more room in the pending budget.

There are `2k−1` summaries of 64 B per site per object, including
the root. Reserve 192 B per pending bulk operation for three roots
and one reusable workspace for all other summaries. The issuer
alone handles 960 B of summaries per object at eight stripes.
For nine per frame each owner's extra read plus write rate is
1,728,000 B/s; charge both to the pool and the incremental service
to the busiest source and target. Keep the original per-position
metadata for the selected commitment.

Rejoin by calendar ID to [Topology 019](topology-019.md)'s Array8,
uniform point demand, no audit credit. For a timing path covering
all 48 original calendars, raw material at **2 PB** leaves **44**
with full links and **40** with a quarter-speed helper. Synthetic
Blend admits 48. At **10 PB** the scaled service budgets admit
48 for both shapes. These are conditional capacity screens, not a
measured compression ratio for an organisation or evidence of eight
independent failure domains.

## One timed CPU trial

On an AMD Ryzen Threadripper 7980X, 128 logical CPUs, Linux 7.3.8,
release build, pre-create separate groups of 24 and 48 workers.
Rotate the four combinations across generations, discard only the
four declared warmups. The issuer and both owners have distinct
copies in memory. Workers wait until the scheduled arrival of
**each** piece. The clock starts at the common origin, not at the
first successful wake-up. No artificial skew or propagation.
Adjacent pairs hand off immutable summaries; no level-wide barrier.
The joined and local checks share the same arrivals and roots.

| Stripes × pieces | Issuer median | Local min / median / max | Joined median | Latest first access median | Late starts / 31 |
|---|---:|---:|---:|---:|---:|
| 8 × 1 | 52,218 | 44,867 / 70,086 / 104,659 | 68,233 | 31,737 | 19 |
| 8 × 25 | 38,998 | 36,654 / 50,346 / 576,494 | 50,306 | 18,957 | 16 |
| 16 × 1 | 48,623 | 28,322 / 80,342 / 163,439 | 81,654 | 33,460 | 29 |
| 16 × 25 | 50,216 | 37,627 / 73,712 / 151,331 | 73,812 | 29,073 | 31 |

All times in ns, before the additional 160 ns debit. **0/124** met
13,896 ns for the issuer, Local or Joined, with or without that debit.
In 95 at least one lane hadn't begun reading by the deadline. Even
the best pair of owner roots took 22,673 ns. A preannounced identity
alone cannot rescue these observations. Local finished first 72 times,
Joined 49, with three ties. This paired measurement does not estimate
independent network paths. Neither add the modeled transfer again
nor subtract the late starts. Worker arming alone had medians of
109,518–158,273 ns outside the timed interval; the harness gives
5 ms advance notice. This is **not** sustained frame throughput.

The isolated [resident predicate](../../crates/goals/src/bin/ingress-probe/predicates.rs)
checks three precomputed roots against the current object, generation
and coverage. It is timed separately on an issuer worker, not charged
from that worker's live arrival. Median 60–81 ns. Even with an extra
192 ns read and 160 ns binding, 123/124 fit. The exception was
15,874 ns at 16 × 1, generation 29. Copying and building three
resident roots beforehand took median 269,384–284,287 ns. The CPU
predicate is **not** a timed policy service, authorization signature,
network lookup or durable activation. Exercise policy and order on disk.

### Could faster small requests alone rescue this path?

No. This is a **post hoc necessary bound**, not a change to the
experiment. Give every small request zero processing cost. By the
second deadline (1,892,000 ns) there are 360 small requests. At
most four can precede or accompany the bulk close: the fifth needs
it final, and the lane is FIFO. From bulk readiness, at least
`1 + ceil((360−4)/8) = 46` closes remain. At 40,000 ns after
reserve this leaves 52,000 ns for bulk, or **41,600 ns** before
reserve. All ten deadlines give the same or a weaker bound.
Only **19/124** Local and **18/124** Joined prices, including the
debit, survive even that test. They are not demonstrated fits.

Conversely, make publication free but keep the serial preparation
worker. The first 180 small jobs cost 658,350 ns including reserve.
Only 266,920 ns before reserve remain for bulk. The 576,494 ns
observation still misses. These separate relaxations rule out
claiming a solution from tuning either shared stage in isolation.

## Can a better choice of one early object help?

After observing the trial, [freeze this question](ingress-advance.md)
against its original hash. Replay each non-warmup price against every
server calendar. All late bulk jobs get that row's `local_ns + 160`;
early ones get `resident_ns + 352`. No new timing, no invented future
client input. The two solvers [check nonuniform costs](../../crates/goals/src/bin/prefix-audit/advance.rs)
in both directions, with witness replay for successes. Try each other
single placement that could improve on the first. If the first
already succeeds an oracle cannot gain another success.

| Calendar × measured price | None | First if needed | Any one, free choice | All resident |
|---|---:|---:|---:|---:|
| Original, 5,952 | 5,076 | 5,950 | 5,950 | 5,950 |
| Transfer, 7,936 | 7,876 | 7,920 | 7,920 | 7,936 |
| Original, raw 2 PB full, 5,456 eligible | 4,816 | 5,455 | 5,455 | 5,455 |
| Original, raw 2 PB throttled, 4,960 eligible | 4,519 | 4,959 | 4,959 | 4,959 |

The other six original storage screens admit all 5,952 pairs. The
prior preparation plus reserve peaked at 678,167 ns for one object
and 6,103,497 ns for all, plus 200,000 B of storage per object.
These are isolated CPU and space charges. Physical transport,
ongoing work in that earlier frame and independent durability
still have to fit. Repeating a single observed price across a frame
is a sensitivity test, **not** an arrival or latency distribution.

Of the 874 original gains, **866** were in calendars with only one
bulk object. The other eight were five-object cases. The two original
failures were IDs 186 and 190 with the slow resident check. The 16
transfer failures for any one placement used the slowest 8 × 25
live assembly, also generation 29. All-early avoided them. That
would require **more material**, not better selection. Each sampled
resident price was cheaper; always pinning the first when legally
available gave the same coverage. “If needed” is an offline saving
of prior work, not a causal forecast of future latency.

## Content and two takeovers

The [64-byte summary](../../crates/goals/src/ingress.rs) binds
object, generation, interval, overlapping `aba` count, two bytes
at each edge and a domain-separated digest. A join admits only
adjacent intervals in order. Add both child counts and check the
two possible crossing starts. Retain the new edge bytes, including
for one-byte children. The count composes; the tree digest also
commits to the layout. A self-consistent digest isn't a trusted
expected root. The offline CPU verifier reconstructed 4,608 lane
digests and 384 role roots and checked 128 whole-body indexes.
This is a literal posting control, not general ranked search.

The [disk study](../../crates/goals/src/bin/ingress-recovery.rs)
streams 8 stripes × 5 pieces to an issuer and two owner processes.
They reopen and check their own files. Joined returns compact roots,
Local sends readiness without the roots and compares at each owner,
Resident verifies and pins under the old policy before activation.
The intent binds actor, order, retry, predecessor, epoch and policy.
This tests the events and persisted evidence, not the timing: the
harness waits for acknowledgements to make the cuts precise.

For each layout and both a seam-only and an empty posting, kill the
publisher group, remove B from the live set and re-protect A's
evidence on blank C. Kill that recovery before authorization. Remove
A, issuer and original case metadata. Only C and a blank replacement
D remain for the second takeover. Neither recovery reads the
generator, expected answer or stop labels.

| Cut | Cells | After both interruptions |
|---|---:|---|
| After 17 pieces | 6 | Unknown, no new feed entry |
| Complete but before a vote | 6 | Unknown, no new feed entry |
| One acceptance | 6 | Possibly chosen; finish the same intent on C and D |
| Both acceptances | 6 | Identical survivor to the corresponding one-vote case |
| Reachable reply, ACK uncertain | 6 | Preserve the exact reply bytes |

The six one/both pairs had byte-identical surviving trees, protected
records and final answers. Missing B was never counted as a rejection.
All 30 restored the earlier acknowledged reply on both replacements.
Private staging and a single fresh acceptance could not release the
target. For 18 decisions, read back both votes, rebuild both packet
sets and compare the retry bytes; reject changed intent. Nine complete
empty postings were real misses. Nine seam postings had seven matches
each, none inside a single stripe. Missing coverage was never a miss.
Maximum replay was two positions per takeover, not a two-read open.

| Ten cells per layout | Written B | Read B | Writes | File syncs | Copies | Replay positions summed |
|---|---:|---:|---:|---:|---:|---:|
| Joined | 9,487,040 | 23,765,648 | 3,918 | 2,112 | 380 | 34 |
| Local | 9,486,976 | 24,368,298 | 3,924 | 2,118 | 380 | 34 |
| Resident | 9,518,724 | 26,002,916 | 4,002 | 2,196 | 394 | 34 |

These are instrumented file operations, including readbacks, journals
and recovery reports. Offline scan counts are separate. They exclude
directory metadata, process IPC and harness bookkeeping. One filesystem,
file sync not directory sync, removed trees renamed for audit, no
sandbox, no real media loss. The digests are not signatures. The
second takeover writes both replacement votes under exclusive control,
not an election under partition. Releasing temporary pins does not
erase authoritative history or establish erasure compliance.

## What changed the controls

- [Sei Giga](https://docs.sei.io/learn/sei-giga-specs) and
  [EigenDA](https://docs.eigencloud.xyz/assets/files/EigenDA_Whitepaper-c917fb56c146ebd146abfba3c52648a1.pdf)
  motivate separating availability receipts from retained copies.
  [Ambulance](https://arxiv.org/abs/2606.25099) motivates overlapping
  independent persistence; [Proof-Gated Publication](https://arxiv.org/abs/2608.14643)
  strengthens the central control to compare only compact evidence.
- [FlexTender](https://arxiv.org/abs/2604.27659) makes the cost of
  delayed endorsement explicit. Here a changed grant must fail,
  not silently alter a released position. [EIP-8411](https://eips.ethereum.org/EIPS/eip-8411)
  distinguishes precommitted chunks and later identity. The
  [delegated commitment abstract](https://tches.iacr.org/index.php/TCHES/article/view/13243)
  suggests a separate issuance clock; we did not evaluate its proof system.
- [VeriTS](https://arxiv.org/html/2608.28318v2) motivates checking
  boundaries and the version of the anchor for a negative answer.
  [Revocable streaming](https://store.computer.org/csdl/journal/tc/2025/12/11146795/29GBDJOh5E4)
  motivates the old-pin/current-grant distinction. No trust or
  performance guarantee is imported from any of these systems.

## Reproduce the recorded observation

Use the project environment and set `INGRESS` to the extracted
evidence directory. Keep the original `probe.out` (SHA-256
`7d50cce424ca18c79eb5b35e55e9df79be9f8925c72f5f26516840521c8655bd`).
Do not run the timed producer again during reproduction.

```nu
cargo build --release --locked --offline -p qoredb-goals --bins
let scratch = (^mktemp -d /tmp/opencode/ingress.XXXXXX | str trim)
nu tools/ingress-replay.nu $env.INGRESS ($scratch | path join replay)
nu tools/ingress-controls.nu $env.INGRESS ($scratch | path join controls)
```

[Replay](../../tools/ingress-replay.nu) regenerates the 144 graphs,
112 calendars and 30 physical cases from frozen inputs. It compares
proof trees and the [combined packet](../../tools/ingress-evidence.nu).
The model verifier replayed 364 timing witnesses and 144 deliberately
unsafe alternatives, 1,344 price boundaries with 2,448 reverse calls,
17,136 causal Fill checks, and 576 price rows with 384 storage rows.
Early placement added 39,712 paired schedule checks. The separate
[mutation suite](../../tools/ingress-controls.nu) rejected 13 model,
14 chronology, 14 takeover and eight history/control changes. This
checks consistency, not the authenticity of a clock or experiment.

Evidence SHA-256 `feb497c7c4715f541ee233dccaf016378ca959011f6739f4f74301ed2c27c4b8`;
design observation `observation-de9b8472c1e8a6819e94d918c02ccb51a40f32c2176bfba4a6236608b78321ce`.
No promotion. The [campaign](../campaign.md) keeps the full new-body
case and now asks whether a protected base can support genuinely late
edits without a complete rescan. An authorized workload, independent
inventory, placement and failure profile, operating limits and a
[joint multi-PB run](../baseline-multipb.md) are still required.
