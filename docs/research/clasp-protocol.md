# Clasp: can one version path serve the writer too?

Labs `b419fd9f`. One generated Keel store per arm, exclusive owner,
same Paired format control, trusted publication and no hostile
rollback. Test-only experimental bytes in disposable stores. No
change to the production engine, public formats, qualification or
deployment. Keep all old outcomes, permissions and read obligations.

## Admission

[Pleat](pleat.md) showed why optimizing one read class alone is
insufficient on the second 771 decisions. Hindsight renewal with
one full base, zero recipe bytes and unrounded transfers still
missed by 1.10 MB with non-index input free and 6.60 MB with index
input free. The misses are not additive. The actual freely packed
output leaves about 12.43 MB of 34,247,640 B for all input at
180,100 decisions/s and 8 GB/s. A mutation's predecessor currently
needs the state path, the order path **and** a whole pack. Avoiding
the latter two could change both inequalities. It cannot by itself
fix [Tuck's](tuck.md) separate leaf payments. Test the dependency,
not another packing policy or learned cache predictor.

Follow the distinction between covering a query and proving visibility
in [PostgreSQL §11.9](https://www.postgresql.org/docs/current/indexes-index-only-scans.html)
and [MV-PBT §5.4](https://openproceedings.org/2020/conf/edbt/paper_108.pdf).
Here a checked selected path, branch lineage, candidate enumeration
and in-group overlay, not the mere presence of a field, establish
the latest version. Keep [Crossbar's](crossbar.md) coverage warning
and [the missing predicate](verdict-window.md). This is not a new
isolation algorithm or a way to infer a complete pack from an ID.

## Frozen comparison

1. Compare original full lookup, the same lookup after widening
   and the covered guard. Use a short optional positive byte count
   in the event reference **only for live versions**. The state
   key supplies the sequence; the reference supplies the ordinal.
   Reproduce the exact serialized version charge even on repeats.
   Keep full reads for a tombstone, old row without a stamp,
   application queries, replay, retry and pack verification.
   No dummy payload. Preserve the 64 MiB and 1,024-key limits.
2. Exercise the six predicate kinds, condition and write order,
   stale base, same-group dependency and empty-range phantom, delete,
   repeated delete, restore, fork isolation, changed retry, old pins,
   lagging delivery, relocation and reopen. Compare actual decisions
   and complete events, not just counts. Try a missing or altered
   selected path and the loss of one and then both older payload
   copies. An older pack may not be needed to open the store.
   Challenge a metadata-only **plan** without publishing it on
   damaged input. If it can succeed when the original would refuse,
   reject an unconditional substitution. Never mask a corrupt read
   as a miss. No live writer or actual fault injection on hardware.
3. Run [Tuck's exact two intervals](tuck-replay.md), unchanged
   grouping and verification, on intact files. Measure real raw
   work, encoded index growth, new homes and transfers. Grant all
   arms equal reuse of identical verified index and pack reads
   within each publication, with no cross-publication cache in
   that row. Replay [Pleat's](pleat-layout.md) identical differential
   and renewal rule on each changed trace. Charge old bases, cold
   reads, writes, both payload copies, control and full readback.
   Give all alternatives the same optimistic complete input-cache
   credit separately; do not claim its capacity or refill is free.
   Keep packed and hindsight lower prices distinct from implementable
   storage. Report each interval separately, including the no-benefit
   first fill. Retain the eight-decision cap.

Prediction: live overwrites can avoid the old order path and pack on
intact histories, but not prove their current availability. Stop at
the first unexplained decision, failed coverage, ninth unresolved
decision, changed refusal or unfunded joint cost. Complete the
predeclared controls; do not tune the witness or proceed to adoption
on a failed arm. No synthetic result is field evidence.

Emit one compact `QOREDB_CLASP` marker, identical in debug and release,
with `schema`, `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Exclude random-domain byte lengths and
timings from the pin. Preserve existing report pins.
