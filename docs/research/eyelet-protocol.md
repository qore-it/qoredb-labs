# Eyelet: is the selected version enough to find its pack?

Labs `b951380c`. Use disposable local Keel Paired stores only.
One trusted exclusive owner, no physical reader across calls, no
hostile replacement of the selected root. No user store, production
format or service change. Do not reuse the experimental stores.

## Decision before building

On [Skein's](skein.md) second 771 decisions the ideal renewal bound
with only the final order leaves paid still missed by 4.94 MB in
debug. Removing those leaf reads saved another 5,034,010 B but
left only 44,794–92,068 B for all omitted work in two profiles.
This assumes sharing 4,626 prior pack reads down to 1,170.
At the original grouping, writing a new 32 B digest per event and
checking it costs 296,064 B on 4,626 events even before amplification.
Therefore replace the existing representation too. The old
order path repeatedly stores the same digest, addresses and file
metadata. Give the strongest paid control the same compaction.
Do not assume a faster lookup or more training can close the gap.

Unlike [Clasp](clasp.md), always fetch and verify a whole selected
copy on every actual guard hit. Unlike [Edge](edge-023.md), pay
for obtaining the selected entry and renewing it on this workload.
Unlike a [reserved address](anchor-rank.md), require exact bytes
bound by a selected parent. Compare [Rollover](rollover.md) and
the [exception directory](directory-order.md). A version-selected
position and a bare replay position are different inputs.

## Frozen arms and prices

* Repeat the original, unstamped, **uncached** five hundred and
fourteen triples of Skein. Compare original JSON, compact order
and compact 10 B event references, the same compact order with
extended references but forced order reads, and that extended
layout with direct reads enabled. Keep the current order tree
for bare cursors, retries, moves and fallback. No new unpriced map.
* For fresh JSON/hot packs derive the two fixed file IDs and
retain revision, length, digest and exact span. Charge any other
placement or encoding explicitly. On each version carry the
original checked pack data and a bounded ordinal backstep. Never
substitute a neighbour or infer fixed grouping on real reads.
On relocation, invalidate that original first position in the
same selected root. Keep at most four exceptions. On overflow
raise a monotone prefix cutoff past the smallest exception;
everything in that prefix pays for the order path. Never drop a
diversion to save space. Repeated moves must not grow a chain.
* Price actual file work, both copies, control, full verification,
lookup and retirement. Also give each arm the same hypothetical
one-read-per-publication credit and [Pleat](pleat.md) renewal and
pooling rules. Charge a separate radix-four control on the actual
known triples, including updates, cold selection and height growth.
Do not replace variable-width addressing by division outside that
control. Use 34,247,640 B per 771 decisions for the entire 8 GB/s
at 180,100 decisions/s. Distinguish observations, conditional prices
and lower bounds. No hardware timing or qualification.

## Prediction and stop

Direct reads should avoid all 13,878 predecessor order calls on the
unmoved dispersed workload. The extra index bytes or a compact paid
control may reverse the gain. Challenge group widths 1–8, varied
payloads, nonwrites, forks, retries, a lagging cursor, old pins,
repeated moves through exceptional cutoff growth, abandoned
replacement, recovery, format changes and address limits. Damage
selected state, the old order path, a neighbour and one then both
body copies. Compare refusal, not just successful answers. Use
nonpublishing previews on damage. Stop adoption on a changed
refusal, stale selection, ninth unresolved decision, hidden
directory or unfunded joint cost. Finish the frozen controls.

Require one identical compact `QOREDB_EYELET` report in debug and
release, with `schema`, `protocol_sha256`, `synthetic:true` and
false `hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Separate domain-dependent lengths from
the structural pin. Preserve prior pins.
