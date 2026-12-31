# Selvedge: one conditional week on the two online profiles

**Even granting an inexpensive base route, the cost of a second
read matters.** With 512 B random transfers, the modeled first
week costs 7,968,536,152 B/s if every original miss can be reused
and no separate proof request is needed. A second independently
exposed verification read takes it to **8,192,274,173 B/s** at
the same placement. Neither number is a device measurement.

[Model](../../crates/goals/tests/selvedge/online.rs) ·
[Common meter](../../crates/goals/tests/apron/traffic.rs) ·
[Retirement](selvedge.md) · [Replay](needle-replay.md)

## Give the base a different locator

At 2 PB use 24 prefix bits and 24 slots with eight-byte positions.
The literal route fails [the replacement test](loom.md). Instead
give each arena a **hypothetical two bits per old member** to name
one base page, plus a 64 B selected binding. A relevant static
control is Hermann et al., [Engineering Minimal k-Perfect Hash
Functions](https://doi.org/10.4230/LIPIcs.ESA.2025.99), abstract
and §§1–3. A capacity-bounded bin for every member would suffice
on the base; a nonmember still needs an exact check. No construction
at this price for these inputs, or under live replacement, is assumed
verified. The traditional [page split](https://doi.org/10.1007/BF00288683)
changes the old pages instead. These are different obligations.

In the [balanced frame order](loom.md#separate-retirement-from-the-transaction-clock),
each arena receives 720 names daily. Group 24 **already decided**
arrivals per arena, one per visit, into an immutable packet. The
protected front must check all newer decisions at the same cut;
aggregation does not allow 24 unresolved positions. There are
210 such publications per arena per week, 4,538,520,000 overall.
Grant a later cold publisher the ability to handle 24, not the
eight-at-a-time admission boundary of the [file test](needle.md).
Before publishing, retain up to 24 original verified miss pages
per arena. Their evidence is reusable only if the selected arena
and relevant permissions remain valid. A failed check must not
release a stale answer. No parallel publisher is implemented here.

| Logical resident or recovery demand, 2 PB | Bytes |
|---|---:|
| Initial base pilot and one current binding per arena | 898,000,212,000 |
| Plus 8 B for each weekly rule | 1,769,396,052,000 |
| Plus original miss pages | 2,034,964,308,000 |
| If prior packet bindings also stay resident | 2,325,429,588,000 |
| Literal cuts, bindings and rules, even before buffers | 2,815,308,792,000 |
| Largest arena, route reload | 95,311 |
| All routes reloaded once including old packet bindings | 2,059,861,332,000 |
| Old and new logical files for a single end fold | 7,890,122 |

The apparent RAM fit has **13,035,692,000 B** left for every
other structure. No CPU index, second serving copy, hot name map
or simultaneous old route is included. Record 192 B of rules and
a 64 B update per packet. Replay in order, consume intermediate
bindings and keep just the current binding per arena. A cold
serving node must obtain current trusted selection independently;
a journal cannot deem itself current. The report also charges a
reload with one separately rounded request per packet. Neither
reload demonstrates availability while it runs.

## What crosses each interface

Reuse [Apron's](apron-tiers.md) point mask 30, membership triangle
1, ten-spoke ordered log and their five joint loss classes. Keep
the point selector or body reconstruction choice consistent across
all tiers. The 512 B unrounded cases reconcile exactly against the
coefficient ledger. Keep 256 KiB bulk block requests, 8 MiB bulk
object streams and 512 B random object ranges. Both protected
membership and the route journal are **sequential** outputs with
verification readback. Rounding to 4 KiB affects the random block
reads, not individual changes in these output streams. It's a
sensitivity, not a mandatory service unit.

Hot decisions remain synchronous on the protected block authorities
before ACK; never count NVMe scratch or a later upload as a vote.
Include one 32 B seal per 512 B of membership and ordered answers
on the block tier: 26,300,939,520,000 B old and 798,779,520,000 B
new unprotected. Price old custody, new protected writes and
readback. Charging **storage** for a seal is not the same as
getting the right seal at lookup. Keep a separate row for one
independently exposed proof request. The uncharged alternative
needs the right evidence on an already paid path. The two rows
with one extra request have the same price but different causes.

| 2 PB, B/s, same assignment | 512 B | 4 KiB |
|---|---:|---:|
| Pooled membership only, no route, seals or refill | 7,903,968,271 | 11,416,646,671 |
| Paid route, stored seals, one bulk refill, held sources | 7,968,536,152 | 11,481,214,552 |
| As above, scattered refill instead of bulk | 7,970,472,692 | 11,510,155,800 |
| Reread every source instead of holding it | 8,192,274,173 | 13,498,744,573 |
| Hold sources, fetch a separate proof per fresh check | 8,192,274,173 | 13,498,744,573 |
| With separate proofs and 1,801 extra hit pairs/s | 8,245,756,669 | 13,668,413,181 |
| Held sources plus a full end fold, no extra proof accesses | 8,760,539,648 | 12,273,218,048 |

At 512 B the extra-read boundary is **54,921/s** (7,999,999,229
B/s); 54,922 costs 8,000,000,765. Reoptimizing all placements
still costs 8,186,915,181 for a proof on every miss. The hit row
adds a retry and a separate positional replay per pair. Charge
the retry name page and proof, up to four straddling ordered
sectors and their proof reads. The fold row reads and replaces
the whole membership base including the new packets, seals and
pilot output once; it doesn't move any old event or ordered answer.

### The conditional held-source row at 512 B

| Role | AWS | Local | Read B/s | Write B/s | Weekly read / write requests |
|---|---|---|---:|---:|---:|
| Disposable | NVMe | NVMe | 11,526,400 | 90,000,000 | 108,924,480,000 / 207,641,602 |
| Protected hot state and mutable index | EBS | SSD | 1,394,891,351 | 659,910,475 | 594,824,931,038 / 1,718,748,454 |
| Online sealed history and outcomes | S3 | RustFS | 4,899,432,300 | 912,775,628 | 242,258,472,564 / 65,809,097 |

Rates are rounded up separately. If EBS and S3 traverse remote
interfaces that is **7,867,009,752 B/s** remote payload; if local
SSD is directly attached and RustFS remote it is **5,812,207,927**.
If RustFS shares the SSD pool, add its internal storage and repair
traffic to that pool. No bucket, volume or process establishes an
independent surviving site.

The block role needs 917,178,181,562,322 B including reserve and
replacement overlap, 2,568,502,282 B/s provisioned and 1,232,936
requests/s. The object role needs 7,622,337,467,173,334 B; another
loss can raise just that role to 6,017,007,927 B/s. Size for each
maximum but don't add noncoincident maxima. As in Apron the two
lane examples are illustrative, not quotes or limits. Compute costs
from each environment's actual capacity, transfer routes, request
classes, power, operators and provisioned throughput. No provider
account was accessed. Latency, search, migration, emergency repair
completion, prices and durable service remain unverified.

At 10 PB the 4 KiB held-source row is 30,556,362,694 B/s under
the proportional cap, but even this speculative route with buffers
needs **5,636,971,512,000 B**. One successful period cannot establish
indefinite operation. Split before reaching per-arena page and ID
limits; preserve old references, overlap, active grants and policy
during each handoff, or refuse before exhausting reserve. A paid
transition to such a scheme is still missing.
