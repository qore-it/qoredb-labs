# Apron: what goes to NVMe, block storage and online objects?

**The cost of a leaf write depends on what actually crosses the
storage interface.** At the 2 PB checkpoint, rounding selected
random block operations to 4 KiB raises a named joint screen from
8.011 to **12.979 GB/s**. A full NVMe membership mirror including
one refill lowers the latter only to 12.662 GB/s. With 512 B random
operations the mirror actually increases the bill. This is a
comparison of proposed placements, not measured AWS or local rates.

[Storage choices](../scale-model.md#storage-profiles) ·
[Service](apron.md) · [Tier assignment](../../crates/goals/tests/apron/tiers.rs) ·
[Operation counters](../../crates/goals/tests/apron/traffic.rs) ·
[Replay](tenon-replay.md)

## Same logical authority, different physical bills

| Duty | AWS | Local |
|---|---|---|
| Scratch and optional verified read mirror | NVMe | NVMe |
| Protected synchronous hot log, decisions, mutable membership, point selectors, clock | EBS on SSD | SSD |
| Sealed online historical data and ordered outcomes, bulk ranges, backlog replay | S3 | RustFS |

Before ACK require the original complete protected decision on
the block-backed authorities, including order, dependencies, exact
retry and payload. The model retains four home writes; a write
count is not the commit protocol. Neither the NVMe mirror nor an
eventual object upload is the only surviving evidence. No HDD,
physical tape, offline restore or new application source.

The proposed handoff keeps hot coverage while sealing immutable
objects, checks the complete new contents and index generation
before switching, then waits for old readers to release references.
An interrupted or incomplete copy cannot justify an absence. Keep
scope, policy, erasure and replay positions across moves. Block
admission before exhausting reserve. Actual implementation still
needs the distributed switch, bounded reader retirement, object
authentication and verified failure mapping. A bucket or an endpoint
does not establish a failure domain. This study did not access a
cloud account or construct an installation.

## How to read the numbers

Use the resident direct-screen winner at 2 PB: 30 high bits,
39 slots, radius two and 48-bit positions. Keep the same geometry at
10 PB to expose scaling; its resident route does **not** fit there.
The report also includes 32 high bits and 29 slots, a reference
point that already fails [Lintel](lintel.md) at 2 PB. The tier
assignment fixes point mask 30, membership mask 1 and ten spokes
on ordered answers. Keep the loss pair fixed while adding all work.
For every class check both reconstruction choices for the point
symbols and reconcile the unrounded case exactly to the existing
[Folio](folio-service.md) and [Thimble](thimble.md) ledger.

* Retain [Triad's live terms](triad-service.md#terms-and-the-156-row-cost-ledger).
  NVMe handles the initial 64 B read per request and 90 MB/s
  discarded scratch writes with one second of scratch space.
  Block handles four home writes per frame, two tail streams, the
  conversion read, hot audit and home loss. The four-rate backlog
  reader, movement pair and 3× ranges use online object storage.
* Allocate the protected point selector fraction to block and the
  remaining immutable point bytes to objects. Keep the separate
  navigation read and its audit. On point queries charge the selector
  and two body halves. If both copies of one symbol are missing,
  charge its three reconstruction reads instead of one. Do not
  lose both the selector and a body half on the same point.
* Include audit, repair sources, replacement write and readback for
  each protected plane. The reported capacity includes one role's
  replacement overlap and 20% reserve, before unpriced structures.
  The optional mirror keeps a full logical membership copy, pays
  for all changed records, reads its refill from block and writes it
  on NVMe once per week. Grant a verified hit for every fresh check,
  even through refill. Neither the mirror nor this availability is
  proved. The no-mirror case prices all such reads on block.
* Model one independent request per random transfer, including
  512 B range reads on objects, not one whole object per point.
  Use an optimistic 256 KiB maximum for block and NVMe streams,
  splitting each synchronous frame separately. Use 8 MiB packed
  object streams, with a possible final short request per stream per
  week. Count write and readback separately; no implicit updates of
  bytes inside an object. One-week stream rounding is favorable:
  per-role boundaries, additional manifests, retries, range
  fragmentation and smaller freshness batches can all cost more.
* The unrounded case keeps isolated record charges. In the two
  block cases, instead give away all but **one block per changed
  leaf per path publication**, using [Rake](rake.md)'s lower count,
  three writes, three readbacks and an old parity read. Round random
  membership, clock and selector reads to the stated block unit.
  This can undercount writes even at 512 B. Neither 512 B nor 4 KiB
  is asserted to be a provider minimum. Frame streams and the
  packed old-stock charge are held fixed to isolate this change.

## Simultaneous transfer at the worst total, B/s

| 2 PB, both profiles | NVMe | EBS or SSD | S3 or RustFS | Total |
|---|---:|---:|---:|---:|
| Unrounded, isolated records | 101,526,400 | 2,097,348,773 | 5,812,207,927 | 8,011,083,100 |
| 512 B, grouped | 101,526,400 | 2,200,828,199 | 5,812,207,927 | 8,114,562,526 |
| 512 B, grouped + mirror | 361,505,789 | 2,269,760,026 | 5,812,207,927 | 8,443,473,741 |
| 4 KiB, grouped | 101,526,400 | 7,065,063,541 | 5,812,207,927 | 12,978,797,868 |
| 4 KiB, grouped + mirror | 361,505,789 | 6,488,516,967 | 5,812,207,927 | 12,662,230,683 |

Rates are rounded up independently for display. The workload at each
interface is deliberately identical. **The network paths are not.**
If both EBS and S3 traverse remote interfaces, the 4 KiB row moves
12,877,271,468 B/s of remote payload. With directly attached local
SSD and remote RustFS the corresponding amount is 5,812,207,927 B/s.
Neither includes protocol overhead or previously unmodeled internal
replication. Where RustFS uses the same local SSD pool, include
its backing reads, writes, coding and repair on that pool too.
The local object service isn't free because storage is self-hosted.

At 10 PB the 4 KiB no-mirror row costs 32,002,173,535 B/s, versus
32,973,844,244 with the mirror. The proportional 40 GB/s charge
does not fix the RAM limit or the earlier 2 PB deficit.

## Sizing and monetary inputs still needed

For the 2 PB 4 KiB no-mirror row, block demand is 5,761,203,778 B/s
read and 1,303,859,764 B/s written. Before applying 20% reserve
it needs provisioned rates of at least 8,831,329,426 B/s and
1,704,098 operations/s. Including reserve and replacement, the
model needs 897,789,575,908,250 B in the block role and
7,622,337,467,173,334 B in online objects. The optional full mirror
needs 121,824,254,727,660 B on NVMe including scratch and reserve.

The report includes two **illustrative** capacity divisions, not a
purchase recommendation. At 3,000 operations/s and 125 MiB/s per
EBS allocation the rate alone requires at least 569 allocations,
versus 68 by bytes alone. At an assumed local rate of 20,000 and
500 MiB/s, those counts are 86 and 17. Neither includes capacity
per device, queueing, latency tails, load imbalance or fault-domain
requirements. On AWS check the [instance and volume limits together](https://docs.aws.amazon.com/AWSEC2/latest/UserGuide/ebs-optimized.html).
Local controller, power-loss and path evidence remains necessary
under [D077](protection-sources.md).

At the worst total there are **242,258,472,564** object read requests
and **65,809,097** writes per week. Increasing bulk object size from
8 to 64 MiB changes total requests from 242,324,281,661 to
241,970,535,213. Small point reads remain. A different loss can
raise object demand alone to 800,669 requests/s and 6,017,007,927
B/s: provision for that too, but do not add separate maxima. The
report also prices 1,801 extra retries plus 1,801 independent
position reads/s, granting at most one extra membership access on
a pivot hit and charging straddles on the ordered answer.

Price each profile using its own capacity, provisioned IOPS and
throughput, request classes, transfer routes, operations and energy.
For example, a charge of one currency unit per million object reads
would contribute 242,258.47 units per week in the named row, independent
of byte fees. This is a sensitivity, **not** a quote. Region, volume
and instance set, actual hardware, prices, fault independence, link
placement, latency, ranking and sustained service are not verified.
No qualification or deployment follows.
