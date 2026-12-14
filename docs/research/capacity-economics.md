# What would one growing multi-PB domain cost?

**Planning arithmetic, not a deployment quote.** In the 50 PB case
another year of 100 MB/s adds 3.1536 PB. Even raw triple replication
would then require a sustained **87.89 GB/s** to replace one whole
lost copy in seven days, alongside service. Applying the small
[Native](capacity-027.md) frame ratios instead raises this to
581–594 GB/s. No site independence, achieved throughput or matching
hardware is inferred.

[Assumptions frozen before measurement](capacity-fleet.md) ·
[measured inputs](capacity-resources.json) · [price snapshot](capacity-prices.nuon)
· [calculator](../../tools/capacity-fleet.nu) · [rate and request budgets](../../tools/capacity-fleet-budget.nu)

```nu
nu tools/capacity-fleet-tests.nu
let f = nu tools/capacity-fleet.nu | from json
$f.compute
$f.scenarios | select pb case protected_bytes provisioned_bytes hetzner.binding_1g gcs.stored_gib
$f.sensitivities
```

The no-argument calculation uses the checked-in inputs. With `DATA
INPUT_JSON` it also accepts an extracted study directory containing
the frozen `plan.json`, `prices.nuon` and `frozen.sha256`, and an
explicit resource record. Use `docs/research` as DATA for a new
local measurement against this price sheet. See the [run book](../reference.md).
Bytes and money in the JSON are integers; monetary fields use
millionths of the stated currency. Some byte counts exceed exact
JavaScript `Number` precision.

## Which bytes?

One domain, decimal units except where marked. Each starting size
is retained logical payload. `now` reports the starting case. Main
rows use **year end**, not the average storage bill over the year.
Add 100,000,000 B/s for 365 days, no expiry. The measured byte
denominator excludes deleted and logically erased values.

1. **Raw3**: three full copies of payload, zero indexes, receipts
   or framing. This is a deliberately incomplete cost control.
2. **FramesLow/High**: all three live replicas together, including
   the promoted learner, their ledgers and serving stores. The
   three final Native histories used 4,803,335 / 242,117,
   9,757,919 / 483,781 and 14,710,616 / 725,445 committed frame
   bytes / retained bytes. Round up to ppm, then hold **19.838901×**
   and **20.278059×** for stress tests. Do not triple again or add
   the local allocation a second time. Small repeated writes, fixed
   metadata and these encodings strongly affect these ratios; they
   are neither lower bounds nor empirical PB-scale estimates.
3. **Coded8Cold**: remove the last 8.64 TB from cold storage and
   keep that day hot in three copies. Charge 8/5 for the rest and
   another 8/5 on a hypothetical **64 B of decision and index
   state per 472 B version** across the entire history (216,950 ppm).
   Charge both the hot write and cold conversion. No proof that
   this is enough metadata, that the eight sites exist or that
   cold packets alone can serve a current read.

Uniformly provision each live site at the heaviest site's share
divided by 0.8. Add one **full protected set** as an independent
backup and provision one overlapping replacement site. The coded
model allows a hot share at any site. Free space is a fraction of
*provisioned* storage, not a 20% surcharge. The overlap is not paid
for by assuming an inaccessible failed site's free space survived.

| Starting PB | Layout | Live PB | With reserve, backup and overlap PB | Audit GB/s | Lost site GB/s | Full restore GB/s |
|---:|---|---:|---:|---:|---:|---:|
| 2 | Raw3 | 15.46 | 45.09 | 5.96 | 8.52 | 25.56 |
| 2 | Native stress | 102.24–104.51 | 298.21–304.81 | 39.45–40.32 | 56.35–57.60 | 169.05–172.79 |
| 2 | Coded8Cold | 9.38 | 24.97 | 3.62 | 1.95 | 15.50 |
| 10 | Raw3 | 39.46 | 115.09 | 15.22 | 21.75 | 65.25 |
| 10 | Native stress | 260.95–266.73 | 761.11–777.96 | 100.68–102.90 | 143.82–147.01 | 431.47–441.02 |
| 10 | Coded8Cold | 23.91 | 63.58 | 9.23 | 4.95 | 39.54 |
| 50 | Raw3 | 159.46 | 465.09 | 61.52 | 87.89 | 263.66 |
| 50 | Native stress | 1,054.51–1,077.85 | 3,075.65–3,143.73 | 406.83–415.84 | 581.19–594.05 | 1,743.57–1,782.16 |
| 50 | Coded8Cold | 96.59 | 256.63 | 37.26 | 19.97 | 159.70 |

Audit scans all live protected bytes once per 30 days. Lost-site
rates are **target writes**. Raw copies split donor reads between
two survivors. Ordinary coded reconstruction needs five cold
shares, plus a copy of the lost hot share. At 50 PB it reads
**99.80 GB/s**, more than Raw3's 87.89. A full restore is a separate
seven-day exercise: read the entire backup and write the same
protected amount to the sites, not just the logical payload.

## Which hardware and costs?

Public list examples checked on 2026-12-14. Not reserved prices.
No tax, volume discounts or currency conversion. These columns are
**different products** and do not add up to total cost of ownership.
Both contain the full backup. The monthly numbers below exclude
the transient replacement; its capacity and prices are separate
in `servers_with_rebuild_*`, `monthly_eur_micro_*_rebuild` and
`overlap_usd_micro_month`.

| Starting PB | Layout | 1 Gb/s rent M€/mo | 10 Gb/s rent M€/mo | Object storage M$/mo |
|---:|---|---:|---:|---:|
| 2 | Raw3 | 0.515 | 0.116 | 0.576 |
| 2 | Native stress | 3.376–3.449 | 0.767–0.785 | 3.809–3.893 |
| 2 | Coded8Cold | 0.331 | 0.073 | 0.349 |
| 10 | Raw3 | 1.294 | 0.298 | 1.470 |
| 10 | Native stress | 8.528–8.715 | 1.956–1.997 | 9.721–9.936 |
| 10 | Coded8Cold | 0.803 | 0.186 | 0.891 |
| 50 | Raw3 | 5.187 | 1.195 | 5.940 |
| 50 | Native stress | 34.285–35.044 | 7.893–8.069 | 39.284–40.153 |
| 50 | Coded8Cold | 3.166 | 0.731 | 3.598 |

**Server example.** [SX295](https://www.hetzner.com/dedicated-rootserver/sx295)
at €879/month, €439 setup, 14 × 22 TB raw HDD and 256 GB RAM.
[10 Gb/s](https://docs.hetzner.com/robot/dedicated-server/network/10g-uplink)
replaces the 1 Gb/s link, [€43/month extra](https://docs.hetzner.com/robot/dedicated-server/dedicated-server-hardware/price-server-addons).
Count the greater of storage and ports at each live site. Charge
live writes, a backup stream, 200 MB/s useful point reads distributed
over survivors, remote audit and the larger of donor and target
traffic, then require 20% spare bandwidth. Coded point traffic
assumes uniformly rotated systematic locations, so a missing 1/8
needs five reads instead of one. Count backup ports separately for
full restore plus incoming writes. This is an explicit bandwidth
envelope, not a measured disk, switch or full-duplex model.

At 50 PB FramesHigh each live site needs **1,459** servers by
capacity, versus **7,342** by 1 Gb/s ports. 10 Gb/s shifts the
constraint to capacity, giving 8,752 servers with backup or 10,211
with a replacement. Full-month rent with overlap is €9.415M.
The nominal 10 Gb/s external allowance is 20 TB/server, then €1/TB;
an additional repair-only sensitivity prices donor egress assuming
that allowance starts unused. Actual traffic mix and internal
versus billable routing are unknown. This example lists only two
locations. Neither three nor eight independent domains are established.

**Object example.** [Standard storage in Iowa](https://cloud.google.com/storage/pricing)
at $0.020/GiB-month, billed on stored bytes, not unused disk.
Class A/B at $0.005/$0.0004 per thousand. Count live and backup
PUTs, point GETs and audit GETs; repair GETs and PUTs separately.
At 50 PB FramesHigh, 1 MB objects give about $52,561/month in
Class A and $481,766 in Class B; one rebuild adds $1.94M. With
450 GB objects the monthly lines are about $0.12 and $50,626.
Large immutable objects assume ideal packing and one ranged GET
per useful 4 KiB point. They are **not** a synchronous commit or
repair protocol. Price fragmentation, cold metadata and retries
before using these values.

The same case requires 748 versus 13 initial bucket equivalents
with reserve, using [1,000 writes/s and 5,000 reads/s](https://cloud.google.com/storage/docs/request-rate).
These are ramp estimates, not assigned buckets or hard ceilings.
Both sizes are below the [object limit](https://cloud.google.com/storage/quotas).
Same-region storage-to-compute transfer and a tiered internet
egress case are distinct. A single full live pass sent out at the
listed internet tiers would cost about $80.30M. One region is not
a substitute for independent sites.

**Compute and memory.** As an interface-only example, use
[N2-standard-32](https://cloud.google.com/compute/vm-instance-pricing)
at $1.553888/hour and the [32 Gb/s ceiling](https://cloud.google.com/compute/docs/network-bandwidth),
showing 3 Gb/s outside-VPC flows separately. At 50 PB FramesHigh,
audit needs at least 130 such interfaces, donor traffic 186, and
the separate backup restore 558, after reserve. That is about
$147,464 for 730 hours of audit interfaces and $48,556 for seven
days of repair interfaces. No CPU, latency or concurrent traffic
qualification follows. At 450 W per server and €0.30/kWh, the
8,752-server example would spend €862,510/month on energy alone
**if owned**. Both energy inputs are hypothetical; do not add this
to rent.

At 53.1536 PB and one version per 472 B, even one sharded **4 B**
resident coordinate per version needs 450.45 TB fleet-wide before
reserve. Raw3's 10 Gb/s fleet has 55.30 TB per live site versus
187.69 TB required per site with reserve. The high-frame stress
case has enough boxes for 4 B, not 8 B. This excludes other memory
and does not solve [routing](weave-025.md). Charging four times
the coded index assumption raises the 50 PB object-storage line
from $3.598M to $4.887M/month. Even a free per-size storage-price
chooser among these four rows picks the **same** coded layout every
time, without earning its unavailable failure domains.

The **separate serial budget** at 1,888 B/decision is 52,967
positions/s rounded up, or 13,242 four-position groups/s. Use the
exact byte ratio for the 80%-occupancy budget: 15,104 ns/position
or 60,416 ns/group. At 1,000 B these become 100,000/s and 8,000 ns.
The measured Native means imply 689–1,012 ideal independent
foreground lanes or 576–882 busiest-voter equivalents at the larger
size. This is arithmetic at unchanged local service time, **not**
a way to partition one order, a core count or a forecast.

No confirmed independent placement, switch and disk limits, energy
measurement, staff costs, restore exercise at scale or owner cost
ceiling. The [qualification requirements](../baseline-multipb.md)
are unchanged.
