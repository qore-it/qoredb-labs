# Frontier 029 — joint resource ledger

Part of the [freeze](frontier-protocol.md). Each row is one
architecture on **one** traffic mix, not the best stage from each.
Use decimal units and integer ceilings for demands, floors for
capacities. All costs below are assumptions, not sufficient data
formats or owner requirements. No compression or audit sharing.

## One retained stream

`U=100 MB/s`. Span offers `ceil(U/1888)` decisions/s, four versions
per decision, one in four decisions private (round up). For Mix
take 100 identical frames/s with `s` small and `m=10-s/200` bulk
offers per frame. Charge all `100(s+m)` positions, `100(s/2+m)`
committed versions, `100s/4` private updates if private. Keep
the **entire** conflicting input, `100000s/4` B/s. Some applications
could retain a digest instead; give that away only in the floor.

`B` = U + conflicts + 128 B/position + 32 B/version + 128 B/private
update + 512 B/bulk. Keep the last charge in storage even when
using the one-lane timing control. All include the position map,
policy binding and retry evidence in the declared envelope.
Treat larger required metadata as a miss, never silently omit it.
One day hot, then retire only after the cold representation is
verified. Use separate unshared authorities for different domains.

For a demand-weighted sensitivity use the measured **9214** distinct
term/document pairs, **1839** distinct terms and **650631** bytes
of dictionary strings over **724992** B of fresh Span documents.
One full index costs `I=ceil(U × (12×9214 + 16×1839 + literals)
/724992)` B/s. Literals = 650631 or zero. The 16 B entry in Borrow
is a short fingerprint and physical word locator. Postings are
conditional dense ordinals, frequencies and offsets, not permission
to discard source identity. Vocabulary growth, updates, versions and
hot keys need independent production evidence.

Use eight equal, separately searchable and authorized populations.
One ranked query is scoped to **one** population, not a query over
the whole PB history. Index `k=1..8` populations and charge
`J=ceil(Ik/8)`, or `k=0` for Scan. Total uncoded stream
`D=B+J+U×[Twin]`. Count even the separate serving copy in maintenance.
Cold guarded rate `C=ceil((D+ceil(16D/4096))×4160/4096)`.
One hot member `H=86400D`, one cold equivalent
`V=C×(PB×10^15/U−86400)`. Use 4 hot copies (including overlap
and reserve, **not** extra votes). Let `a` be the cold share per
site and `n` the site count. Live inventory `S=4H+n×ceil(aV)`.
Use S for audit and list-price storage. Report S again plus one
full independent backup and the heaviest overlapping site, with
20% space reserve. This is a **space** sensitivity; don't call
the background test a backup or full-restore bandwidth guarantee.

## Who serves after loss?

Use three placements, crossing 2, 10 and 50 PB. One hot voting site
lost. Cold Three uses three full copies and two surviving helpers.
Pair4 and Array8 use the [earlier](topology-019.md) stronger cold
test with one lost and one further helper withheld. Charge the
heaviest hot placement at the lost site. Assume the two serving hot
sites are fast helpers if possible. This is favorable placement.

| Name | n | a | Available donors | Uniform random read factor |
|---|---:|---:|---:|---:|
| Three | 3 | 1 | 2 | 1 |
| Pair4 | 4 | 1/2 | 2 | 1.5 |
| Array8 | 8 | 1/5 | 6 | 2.25 |

With `W=604800 s` let `h=ceil(H/W)`, `c=ceil(aV/W)` and `R=h+c`.
All modeled sites exceed 450 GB/900 s; verify it. Three splits c
between two donors. Pair4 requires c from each. For Array8 with
one helper limited to full or 25% of link budget let
`x=min(ceil(c/2),slow_limit)`; bill x there and
`max(x,c−x)` on each of five fast helpers (half-share repair,
then full decode without the slow helper). Add `ceil(h/2)` to
two fast donors for Array8; split hot across both for other layouts.
For Three split as evenly as possible subject to the slow link
after charging hot. Ingress is summed actual donor rates. Enforce each link, not
just total traffic. Protect neither data nor query service by
pretending eight logical endpoints are eight failure domains:
pair them into four real sites, lose two sites, and even a raw
5-of-8 word is not determined. Report this refusal separately.

## Queries and maintenance

Use cold uniform random 4 KiB points at 200 MB/s useful plus
64 MB/s sequential ranges. Carry the Weave sensitivity: 5×64 B
memory traffic per point and three additional guarded 4 KiB pages
on a map miss. Price all-cold and an ideal uniform resident
fraction `min(1,RAM/ceil(8×versions/s×history_seconds))`. This is
one sharded coordinate per version, not all metadata. Use
`ceil(point_bps/4096)` lookups; round up cold map misses.
Random pages cost 4160 B × the placement's random factor. Use
sequential guarded bytes for scans, no random penalty.

One ranked query prices 128 runs × 512 scoped versions. Read 16 B
per version of authorized visibility and length information for
exact corpus statistics. With a complete index charge a postings
page per run plus ten result pages; for Borrow another random
page per run to verify one candidate representative. For Side
also scan a possible eight-position suffix of 100,000 B each.
With no usable posting coverage scan `65536×472` B of bodies
instead, including the result bodies. Guard sequential bytes at
4160/4096. No permission to treat a miss as empty. The favorable
candidate count is a hypothesis; also withdraw Borrow entirely
and pay the scan. No free Bloom filter or stale rank bound.

Price indexed query fraction `k/8` for Uniform. For Known put
7/8 of requests in a known indexed population and divide the rest
over seven (`(48+k)/56` for k>0). For Surprise put that hot mass in
an unindexed population (`k/56` for k<8). Also allow perfect Rotate
with Known coverage, but every day replace one populated partition
when `0<k<8`. Before it helps, read one eighth of the canonical
history including guards and write a full protected replacement
of one eighth of the posting index. Overlap both generations for
space. Assume perfect change notice; report withdrawal separately.

Pooled work, in addition to point, range and ranked reads:

- Write 4D hot and `n×ceil(aC)` cold. Read 2D to verify the
  original copies and D for archival conversion. Side rereads U
  for the shared builder. Charge 4B of stream service per second
  (current plus 30 days caught up over ten while growing, **B is
  the base rate**, not four bytes). No long-term second stream copy.
- Charge 1% of D per active writer for unselected inputs, once
  written and once verified for disposal on two members, plus
  one hour of temporary retention. Charge 0.1% of S relocated and
  0.01% policy/erasure rewrite per day, each read and written.
  Price an overlapping day's changes in space. This grants safe
  retirement after verification; it does not prove it is possible.
- Add the 30-day audit, actual ingress and R, and any rotation.
  For source limits charge each donor's own repair, half of hot
  verification, its own hot and cold audit, and equal shares of
  queries, subscriber, conversion, relocation, disposal and
  rotation reads. Target writes R + D + its cold archive share.

Use the five [Topology](topology-plan.json) limits per PB after
reserve. Report separate bottlenecks, the minimum common capacity
multiplier and maximum integer search rate with all other work
  fixed. Test its adjacent failing price. Also drop **everything**
except separate cold audit, one repair and raw retained payload
as an impossibility control. A rate fit is not a latency guarantee.
Do not turn a price into qualification.

## Integer conventions

Round up each named byte charge, including sequential guard
overhead on visibility, cold scans and the unindexed suffix. Round
up the indexed queries' share of the rate-weighted **byte sum**
once, not the number of indexed queries/s. For rotation use
`ceil(guarded(B)×history_seconds/8)` read and
`ceil((4×day×I+n×ceil(a×guarded(I))×cold_seconds)/8)` write
before dividing by the shift interval. No charge for visiting an
unselected population on a routed scoped request. Ceil each audit
term, relocation and erasure rate. Apply the 1% charge to each
writer. The space sensitivity is
`ceil((2S+H+ceil(aV)+temporary+rewrite_overlap+rotation_overlap)/0.8)`.
Also expose the raw separate-audit floor per PB, independent of
all foreground costs and without the first-day adjustment:
`n×a×PB/audit_seconds + (a+minimum_donors)×PB/repair_seconds`
with minimum donors 1, 1, 3/5 respectively. This bound assumes the
stated placement, no sharing or compression, and neglects rounding.
