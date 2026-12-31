# Skein: how many checks are really independent?

Labs `57b0f432`. Keep the [Clasp](clasp.md) request stream, serial
guard evaluation, two independently verified files per pack, and
one selected Paired root per original publication. Test-only on
generated local stores, no ordinary format or production change.
No hostile rewrite, power-cut or hardware timing claim.

## Admission and controls

Clasp's ideal renewal with one verified copy per distinct old pack
needed 34,779,966 B in debug, 532,326 B over **34,247,640 B per
771 decisions** (all 8 GB/s at 180,100/s). It kept the live stamps
but gave away order navigation. A full guard does not need those
stamps. A perfect split could avoid reading two unrelated decisions
when only one is requested. Neither saving can be presumed. Removing
all old body input alone would still leave the original unstamped
cold renewal over budget with its full order path.

Unlike [shared root publication](../group-publication.md), do not
delay an offer to form a larger batch. Unlike [sealing a range](../packed-unit.md)
or [D051](../architecture.md#d051--measure-the-read-boundary-and-the-lifetime-of-verification),
preserve the current full-pack refusal boundary as the control.
Sharing a force is different from validating a fragment. Compare the
separate [group formation](https://github.com/meta/rocksdb/blob/4735ecb1/docs/components/write_flow/02_write_thread.md)
and [record framing](https://github.com/meta/rocksdb/blob/4735ecb1/docs/components/write_flow/03_wal.md)
in RocksDB. Do not import its recovery or service assumptions.

## Frozen checks

1. Run the original [two Keel intervals](tuck.md) on Paired with no
   stamp. Keep the original triples as submitted: every dispersed
   triple takes its base from the preceding published head. Do not
   combine across an ACK or split logical publication. Keep the fork,
   consumer, earlier pins, retries and eight-decision cap. Replay the
   complete history on reopen and verify each physical pack.
2. Give all four physical partitions `3`, `1+2`, `2+1` and `1+1+1`
   the same checked pack cache for one publication, initially empty.
   Bound it to 64 KiB of encoded packs, bypass on overflow. Read the
   selected order path and check the address on every demand. Cache
   only complete, verified replies. No cross-call reuse. Reconcile
   against the unshared triple arm. Price duplicate orders, control
   records, writes, readback, cold reads, forces and retirement.
   Report selected index read sharing equally and separately.
3. Enumerate physical cuts per old triple with hindsight. Count one
   read of each demanded unit per publication and pay for the two
   new copies and checks. Give away additional order/locator and
   rollout costs **only** as an explicit relaxation. Check grouping
   against the actual offer boundaries; compare an oracle allowed
   to pool adjacent triples without their ACK dependency only as
   an illegal counterexample, still at most eight decisions.
4. Reprice the narrower control using [Pleat's](pleat.md) unrounded
   hindsight bound with full order navigation, with only the last
   order leaf per successful predecessor lookup, and with the
   predecessor order path free. Retain all other accesses, especially
   order reads needed to update the tree. Charge each verified input
   once. Give all real layouts the same optimistic index pooling.
   Do not combine prices from different runs.
5. Remove or damage the relevant member and a neighbour separately.
   Compare whole-copy fallback, checking only demanded subpacks
   and assembling all available subpacks from mixed copies. Check
   the full two-lane, three-member loss space, same-group reuse,
   retirement on movement and loss before the next publication.
   Distinguish failures after verification within a publication from
   faults already present when checking begins. Never publish an
   experimental plan on a known damaged input.

Prediction: sharing avoids actual redundant reads but cannot cross
caller dependencies. Splitting can reduce healthy body input yet
lose refusal equivalence. Stop on changed selection or refusal,
hidden global state, a ninth unresolved decision or an unaffordable
optimistic bill. Finish the frozen controls; do not tune splits,
train a selector or promote an arm after a failure.

Emit one byte-identical `QOREDB_SKEIN` compact JSON in debug and
release, with `schema`, `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Keep variable physical byte totals separate
and preserve the earlier report pins.
