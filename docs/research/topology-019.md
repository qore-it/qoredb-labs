# Topology 019 — a cheap rebuild can still be an expensive read

**Keep the eight-site code as a conditional control, not a deployment
choice.** It restores a lost zone by reading half the packets on each
of six helpers. But a missing individual page needs one packet from
**every** helper. At 2 PB the modeled peak rises from 7.852 GB/s for
scans to 8.106 GB/s for uniform point reads. Only 8 GB/s is available.
This eliminates 16 of 192 storage cases, **none** of the 87 cases
that already passed the hypothetical publication deadline.

[Protocol](topology-protocol.md) · [plan](topology-plan.json) ·
[read-space](read-space.md) · [cost model](../../crates/goals/src/bin/topology-cost.rs)
· [independent audit](../../crates/goals/src/bin/topology-audit.rs) ·
[decision](topology-019.json)

## Which assumption changed?

The [Repair 018](repair-018.md) planning calculation put the tightest
eight-site case at 7,749,196,224 B/s of 8,000,000,000 usable. It
assumed one useful query byte cost one physical byte. Test the actual
number of packets for retrieving a page, the extra material needed to
locate and check it, and storage after **independently readable** lossless
compression. Leave Mix's uncompressed hot day, uncertain-prefix screen,
first reads, tail, slow subscriber and ongoing maintenance in place.

One independent site has failed; a second is inaccessible to repair
and cold reads. Restore only the first. Do not grant a vote or claim
continued hot availability under two voting losses. Also check the
different case of eight endpoints sharing four failure domains. A
slow path is a separate throttle on one of the remaining repair links.

## Solve for the missing symbol

Each node has 16 equal packets. Store 80 data packets on five nodes
and solve three vector equations for parity on the other three. The
scalar control uses the same geometry but never mixes rows. In both
cases the first and last equations are diagonal, with coefficients
one and `λ²` respectively, with eight distinct `λ` in GF(256).

The array construction adds one off-diagonal term in the middle
equation on half the rows of each node. For a lost node `i`, select
the eight rows where bit `floor(i/2)` matches `i mod 2`. The diagonal
equations determine these rows on both unavailable nodes. No other
node needs anything outside this selection for the middle equation:
its off-diagonal term either flips a different bit or is absent.
Only `i` reaches across the selection. Its eight complementary
packets are therefore recovered too. This is an instantiation of
known minimum-storage repair ideas, not a claim to a new code family.

For one missing packet, take **one row from each survivor**. The
two diagonal equations suffice. Could five individual packets be
enough? All 56 choices of five nodes are bases in each code. A
missing systematic symbol is independent of any four nodes. Its
expression over five is unique, so checking every available basis
rules out every possible five-packet solution without enumerating
the subsets of 96 packets.

| Layout | Available helpers | Whole replacement reads, packets | Minimum for a missing data packet | Uniform mean including direct reads |
|---|---:|---:|---:|---:|
| Pair4 | 2 | one history | 2 | 1.5 |
| Scalar8 | 6 | 80 | 5 | 2 |
| Array8 | 6 | 48 | 6 | 2.25 |

For each eight-site code, 28 unordered pairs of unavailable sites
times 80 systematic packets gave 1,680 direct and 560 missing
requests. All 560 minima were five for Scalar8 and six for Array8,
not averages or guesses. The [second elimination](../../crates/goals/src/bin/topology-access.rs)
reduced 4,972 readable equations including Pair4 and still-readable
data under grouped losses. This counts proofs, not network requests.

**Four groups aren't eight sites.** Remove two groups of two. Four
survivors cannot recover 80 independent data packets from 64 packets.
For every one of the six group pairs and both codes the checker
produced a nonzero codeword that was zero on all survivors. A digest
can detect missing information, not supply it. Pair4 splits ranges
across two lanes, with one endpoint per group in each lane. Any two
groups suffice in both lanes. Triple4 rotates copies over triples of
groups. Neither control gets eight independent links.

## Physical checks

The [file experiment](../../crates/goals/src/bin/topology-files.rs)
used identical generated 320 KiB source words in the two layouts.
It checked every equation at every byte offset and reconstructed
from all 112 five-node bases. For each layout and each of the 56
ordered lost/withheld pairs, it removed the lost packets, withheld
the other directory, opened the selected helper packets, and checked
the reconstruction and all 80 point answers against the original
commitments. All **112 repairs and 8,960 answers** agreed. Corrupt,
misplaced and absent helper inputs and a wrong digest failed in
every case. The separate point checker verified the access counts.

| Across 56 pairs | Repair packets | Point packets | Total application read bytes | Contiguous row runs for one repair |
|---|---:|---:|---:|---:|
| Scalar8 | 4,480 | 8,960 | 55,050,240 | 5 |
| Array8 | 2,688 | 10,080 | 52,297,728 | 6–48 |

That is **40% fewer repair bytes but only 5% fewer bytes** in this
particular combination of one repair and 80 lookups. The 32 packets
saved per repair pay for 32 additional degraded page accesses, or
128 uniformly balanced requests. Neither the test mix nor those
logical runs are measured device seeks. The totals exclude setup,
basis checks, deliberate faults and the following restart exercise.

For one case per layout, the parent killed the installer after five
packets and one pending file, then interrupted its successor after
seven and another pending file. A damaged pending file and a damaged
installed prefix each caused a checksum refusal before resumption.
All 16 final packets matched. **Each successful phase re-read the
entire helper set**: 144 reads for Array8, 240 for Scalar8, not a
single fault-free read bill. The capacity model reserves one normal
rebuild; repeated interruption at scale is not priced as free success.
The same 80 data packets in the grouped trial required 80 reads for
Pair4 and 60 for Triple4. Both recovered every lost share across 12
ordered group pairs. A pilot that restored only part of the rotated
inventory was not counted.

## Compressing a page is not the same as freeing a packet

The [page experiment](../../crates/engine/examples/topology-pages.rs)
wrote 1,024 generated 4 KiB pages per shape, four isolated cohorts.
Each read used a pinned directory verified against the original
SHA-256, checked the cohort and packet guards, bounded the decoder,
and compared the output with the source. A changed directory must
fail at reopen, not return the wrong page and wait for an oracle to
notice. The 16 KiB locator file is read once per layout and shape;
its cost is amortized over all 1,024 lookups. The model does not
prove a production directory will be resident.

| Shape | Stored blocks before packet rounding, single-page bytes | Packed packets | Group-of-four packets | Grouped packet reads for 1,024 lookups |
|---|---:|---:|---:|---:|
| Opaque, pseudorandom | 4,194,304 | 1,024 | 1,024 | 4,096 |
| Logs, templated changing records | 952,429 | 256 | 256 | 1,024 |
| Blend, alternating groups | 2,573,707 | 640 | 768 | 3,072 |
| Shift, only the first quarter structured | 3,383,587 | 832 | 832 | 3,328 |

One dedicated packet per independently compressed page still took
**4,276,224 B** including guards and locators, exactly like raw.
First-fit decreasing placement within each cohort reduced Logs to
1,081,344 B, Blend to 2,678,784 B and Shift to 3,477,504 B. All
packed lookups used one packet. The four-page control uses whole
packets per group, without sharing slack across groups. These
figures are for these particular generated shapes, not estimates
of an organisation's history. No dictionary, learned state,
cross-cohort deduplication or physical erasure is assumed.

The four shapes and four layouts gave 16,384 checked lookups,
23,808 packet reads, 160 refused authorization, corruption,
misplacement or truncation attempts and a clean read after repairs
in each cell. A separate packer checked lengths and per-cohort bin
counts. Physical files used 4,160 B records; these are application
bytes, not aligned device I/O. Price an extra whole 4 KiB read per
raw point packet separately.

## Price the same calendars

Use each original 10 ms Mix frame, not independent best cases.
Hold the logical 100 MB/s and all its metadata. Change **only**
the cold representation. Every logical page pays 16 B to locate it;
each physical packet pays 64 B of guard. Apply the measured packet
fraction before redundancy. Never apply payload compression to
identity, outcome, branch, locator or index bytes in the projection.
Charge conversion of the uncompressed stream, archive writes, the
30-day scan, a whole replacement in seven days and at least 500 MB/s
of restoration for the first unit. The price is a peak reservation,
not the claim that a compressed copy takes seven days to restore.

The shared capacity is 5 GB/s per PB before a 20% reserve. Enforce
the individual sources, repair links, target ingress and target writes
as well. No spare payload, no audit overlap in the primary table.
Each entry is **storage fits / fits also meeting the 32 µs timing
test** out of 192. There were only 87 timing fits to begin with.

| Uniform point demand | 2 PB raw, full links | 2 PB raw, one at 25% | 2 PB Blend, full links | 10 PB raw, full links |
|---|---:|---:|---:|---:|
| Triple4 | 0 / 0 | 0 / 0 | 92 / 68 | 0 / 0 |
| Pair4 | 0 / 0 | 0 / 0 | 128 / 80 | 0 / 0 |
| Triple8 | 100 / 73 | 100 / 73 | 192 / 87 | 192 / 87 |
| Scalar8 | 64 / 56 | 64 / 56 | 192 / 87 | 64 / 56 |
| Array8 | 176 / 87 | 168 / 87 | 192 / 87 | 192 / 87 |
| Local8 | 176 / 87 | 160 / 84 | 192 / 87 | 192 / 87 |

The larger history also gets five times the bandwidth, not an easier
rebuild. Scalar8 illustrates the distinction: at 10 PB its worst
shared demand is 37.984 GB/s against 40 usable but its peak repair
ingress is 22.181 GB/s against 18 usable. With a slow helper, Array8
uses its six-way repair up to the slow quota, then a full decode
on the other five. Its 2 PB peak becomes 8.273 GB/s. When guards
need a separate page read, 87 Array8 joint fits drop to 84 at full
speed and 80 at quarter speed. If every query needs the most
expensive missing page, only 80 joint fits remain even at full speed.

### How much work must go away?

Give a balanced four-group designer arbitrary store fractions
`a ≥ 1/2`, no link constraints and free access beyond the original
200 MB/s. With only two surviving groups, at least
`max(a, 2(1−a))` cold histories must be read for repair. The other
terms are affine in `a`, and all terms increase above `2/3`.
Check both endpoints of the lower interval. Even this relaxation
allows at most **49.7651%** of raw payload to remain in the hardest
2 PB case: **at least 50.2349% must disappear**. At 10 PB the
corresponding saving is 19.3187%. These numbers depend on the
declared metadata and archive obligations, not a universal lower
bound on storage.

At 2 PB and full links Pair4 actually requires at least 51.7905%
saving for uniform demand; Triple4 requires 59.7069%. Logs supplies
enough in the generated test. Blend does not. With one of the last
two links at 25%, Pair4 cannot meet the first-unit floor even with
a free payload: that link allows only 400 MB/s, while each helper
must supply essentially all 500 MB/s of the restored cold share.
Array8 needs 2.5884% saving at full speed, 5.0256% with the slow
link. Opaque supplies neither. All are bounds on **storage**,
not permission to subtract hot transaction work.

### Does predicting locality rescue it?

Local8 puts one sixteenth of ranges on three rotated copies and
the rest on Array8. At 2 PB and full speed with raw payload,
concentrating seven eighths of reads there reduces peak demand to
7.972 GB/s and covers all storage cases. Shifting reads away raises
it to 8.194 GB/s. With this fixed physical split at least 76.36%
of queries must hit the replicated part for the worst shared case.
Move the data and the cost of the move must also be paid.

With the slow helper even perfect hits leave 8.096 GB/s against 8.
And with uniformly rotated roles, Array8 alone already covers every
timing-eligible case at both link prices. No independently permitted
predictive signal or end-to-end advantage over that control was
demonstrated. No model was trained on these synthetic labels.

## What the numbers mean

The table counts 192 **workload calendars**, not organizations,
probabilities or successful production runs. The two competing
designs must both pay for the same failing link, archived metadata,
query demand and synchronized service. There is no measurement of
eight independent power domains, durable network latency, device
amplification, CPU headroom, billing or sustained petabyte traffic.
The compression and coding probes test separate assumptions. We
did not join them into a running database or count one probe's bytes
as a successful deployment of the other. In particular a fully
packed cold stripe, a working locator cache and verified serving
coverage still require implementation in that combination.

For each of 384 size/calendar pairs there are 6 placements, 4 query
patterns and 2 slow-link prices. Each of these 18,432 rows includes
the largest feasible payload fraction in millionths, its bill and
the bill for one more millionth, or an endpoint failure. The
producer uses bisection. A separate implementation builds the
fraction bit by bit, recomputes the helper loads by mixing native
and fallback stripes, and verifies 118,752 bills including the
five sample payload sizes. It also checks all 384 four-domain
relaxations. `limit:null` means even a zero-byte payload fails.
An operating miss cannot be reversed by passing a relative comparison.

## Primary work that changed the controls

Targeted review, 2026-12-13. No external performance result was
transferred. [Optimal-access bounds](https://arxiv.org/abs/2501.12984),
§I, and the [bandwidth/subpacketization trade-off](https://arxiv.org/abs/2610.29144),
§1, motivate specifying row count and helper sets. [Degraded reads](https://arxiv.org/abs/2510.23316),
§II, motivate measuring the individual symbol separately from the
full repair. [Rack-aware repair](https://arxiv.org/abs/2506.18367),
§II, motivates collapsing the failure groups and checking both
access and transfer rather than giving an entire rack free I/O.

[Lance](https://arxiv.org/abs/2504.15247) and [The Price of Random
Access](https://arxiv.org/abs/2609.16731) motivate independent units
and explicit lookup cost. [Reference compression](https://arxiv.org/abs/2507.17300)
and [PerLIC](https://arxiv.org/abs/2611.37389) illustrate extra
decoder state. Even perfect reconstruction in another domain is
not permission to use its data, reference text or weights here.

## Reproduce

Set `MIX_PACKET` to Mix 017's `evidence/packet.json` and `REPAIR_PACKET`
to Repair 018's `verified/packet.json`. Use the project environment
and fresh paths. The file trial removes generated data and interrupts
its own installer processes.

```nu
let d = (^mktemp -d /tmp/opencode/qoredb-topology.XXXXXX | str trim)
let mix = $d | path join mix.json
let repair = $d | path join repair.json
let pages = $d | path join pages.out
let ledger = $d | path join ledger.ndjson
cp $env.MIX_PACKET $mix
cp $env.REPAIR_PACKET $repair
cargo build --locked --offline --release -p qoredb-goals --bins
cargo build --locked --offline --release -p qoredb --example topology-pages
target/release/examples/topology-pages ($d | path join stored) o> $pages
target/release/topology-access ($d | path join access) o> ($d | path join access.out)
target/release/topology-files ($d | path join physical) o> ($d | path join files.out)
target/release/topology-cost $mix $repair $pages $ledger o> ($d | path join cost.out)
nu tools/topology-evidence.nu $d ($d | path join verified) --recorded
nu tools/topology-controls.nu $d ($d | path join negative)
nu tools/topology-physical-controls.nu $d
```

The combined verifier checks the original file hashes, the coded
access proofs and all price boundaries. It emits `packet.json`,
`deployment.tsv`, `four.tsv` and `pages.tsv`. The controls challenge
18 price, binding or no-clobber conditions and 19 changes to the
reported physical evidence. The [joint product profile](../baseline-multipb.md)
still requires representative data, authorized placement, and actual
operating, failure and cost limits.
