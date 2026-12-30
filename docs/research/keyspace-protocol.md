# Can an exact key partition grow without a historical merge?

R2 with R3 and R7. [Common comparison](second-growth-protocol.md).
Change the unit of placement and renewal. Do not change who accepts
a new outcome or evict old retries. [Run Labels](run-labels.md)
excludes a fixed resident daily route with few probes. [Folio](folio.md)
excluded whole-run renewal, not changes to **one key range at a time**.
[Anchor Rank](anchor-rank.md) paid for scattered updates in the
vote. Here update later, out of the already checked hot tail.

[Extendible hashing](https://doi.org/10.1145/320083.320092) suggests
splitting only overflowing buckets; [linear hashing](https://www.vldb.org/dblp/db/conf/vldb/Litwin80.html)
motivates giving away routing in the optimistic comparison.
[Buffered quotient filters](https://doi.org/10.14778/2350229.2350275)
motivate buffering before paying a flash write. Do not truncate
identities or infer a miss from an unchecked filter.

1. **R2**. Model exact storage-side membership with ordered range
   leaves, a paid directory and checked publication. Order by fixed
   scoped identity (a fixed permutation is allowed), not arrival.
   One complete 128 B receipt slot per outcome in 512 B leaves.
   Check against the ordinary branched decisions, all 52 positions
   including the last read-only receipt, same ID in two branches,
   changed intents, a lost ACK, fresh misses and retained old pins.
   Stage while the protected tail advances; reject a stale splitter,
   omitted or changed member, missing selected bytes and policy
   changes. A new binding must account for every old interval and
   still-hot decision. Stop before a ninth unresolved position.
   Cross one home plus two storage losses, or explicitly refuse when
   required coverage is gone. Charge preparations, directory state,
   failures, lookup, splits, verification, retirement and recovery.
   Include skew and the first forced address-width transition or
   explicit refusal. No change to event packs or branch semantics.
2. **R7**. Compare local deterministic packing, full repacking and
   an offline optimum allowed to choose **any** contiguous page
   boundaries and retain unchanged pages. Count physical output, not
   just split operations. Exhaust small schedules against an independent
   control; include scattered, clustered and monotone arrivals.
   Test whether even free foresight with the full hot interval and
   free routing can meet service. A pass in one distribution is not
   an independent workload or permission to train.
3. **R3**. Use [the Folio bill](folio-service.md) with one adverse
   loss held through replacement. Give back the original first
   archive write and readback of each incoming receipt **once**,
   not storage, repair or old reads. Charge all new receipt pages
   at 7/3 plus verification. Challenge a full week with arbitrary
   distinct 128-bit identifiers chosen among old names. Grant
   free source reads, cuts, rebalancing, even clairvoyance and
   no search cost before claiming an exclusion. Give the limits of
   that exclusion: vary independent update granularity, packing
   within a bounded partition and the number of admissible orders.
   Check the first affordable neighbour, including joint sensitivity
   to the [additional temporal read](clock-page-protocol.md).
   A hypothetical per-slot transfer is not a device or atomic write.

Prediction: splitting by identity removes the lifetime run scan
in the small history but disperses cold writes. Even an ideal
choice of sorted page boundaries can fail at the 2 PB checkpoint.
Stop the sorted layout on an unpaid adverse sequence or semantic
failure. Distinguish this from a bound on arbitrary adaptive
dictionaries or the entire database. Reuse [the checked controls](run-labels.md)
rather than running a second label search.
