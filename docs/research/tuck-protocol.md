# Tuck: can a live page pay for another page's last block?

Labs `95d7bd3e`. This is a **layout model** on checked local Keel
publications, not a new store format, device trial or release. Keep
the ordinary semantic control, one exclusive owner, no borrowed
physical readers, upsert-only trees, the selected root, both payload
copies, full page verification and at most eight pending decisions.

## Admission and alternatives

[Darn](darn-cost.md#why-not-tune-the-stripe-size-or-cache-the-input)
missed even with free selected input and one 4 KiB write per changed
page. At 180,100 fresh decisions/s the **entire** 8 GB/s planning
envelope buys 34,247,640 B per 771 decisions. Removing 114 pairs of
write and verification transfers could cover the optimistic 927,318 B
gap, not the real read bill. Pooling the roughly 4.55 MB of complete
Weft frames offers room in principle; it need not be possible at the
required publication boundaries. Do not combine prices from different
studies or treat a positive residual as a joint pass.

* [Sealed units](../packed-unit.md) moved members together. [Shared
  checkpoints](../indexed-checkpoints.md) retained old generations.
  [Needle](needle.md) and [Selvedge](selvedge.md) expose the cost of
  a route. A segment cleaner can copy survivors, check liveness and
  update references instead (Rosenblum & Ousterhout,
  [LFS §§3.2–3.6](https://web.stanford.edu/~ouster/cgi-bin/papers/lfs.pdf)).
  Give unrestricted packing *free* routing and cleaning for a floor,
  not an implementable alternative.
* Change the retirement dependency. Put a new frame at the start of
  its own [Weft](weft.md) bank. A changed **ancestor** can live after
  it in the same 4 KiB block. Work bottom-up, choosing the tightest
  fitting changed descendant host, then lowest bank. Otherwise start
  a new host. Large frames stay alone, block-aligned. Every member
  keeps its own logical pair and a checked, direct physical address.
  Pay an extra 64-bit bank and 16-bit offset in every frame, child
  link and root pin. No free global directory or forward walk.
* Updating a guest alone leaves the host selected. Updating a host
  necessarily replaces every still-live ancestor above it. Challenge
  that implication with an unrelated guest, a single survivor per
  group, reuse of the same pair twice, and a failed switch. Check
  old and new images and refuse stale, missing or damaged members.
  Logical pins and lagging consumers do not block physical reuse.

## What to measure and when to stop

1. Replay the 257 three-decision groups, fork, subscription, ACK and
   pending delivery of [Darn](darn-replay.md). Reconcile the actual
   selected calls and changed frames against Keel. Then grow the same
   domain by another 257 triples. For each triple update 18 distinct
   inventory entities spread 41 keys apart modulo 771, advancing
   the start by one per group; six puts per transaction, 93 payload
   bytes per put. Use a current base and fresh IDs. Keep early
   positions, fork and pending cursor through growth and reopen.
   Price each interval separately. No claim about customer demand.
2. Compare with both whole and predictive banked writes. For **all**
   layouts, count a selected block once within each publication,
   not across publications. Charge a new transfer for each output
   block and full verification after force. Keep non-index traffic
   and name added control costs separately. Report extent work,
   changed and retained blocks, stranded space, address growth and
   bounded restart work. Separate instrumentation and oracle checks
   from what a writer or reader must know. Test interrupted staging
   and selection in the model, not physical power loss.
3. Prediction: a descendant can host ancestors without moving a
   survivor or pinning a chain of old groups, but dispersed **leaves**
   force separate payments even with a perfect chooser. Bound every
   ancestry-only placement by its incomparable changed leaves and
   contrast with a byte floor without ancestry restrictions. Stop on
   aliasing, stale evidence, a hidden index scan, unbounded debt, a
   ninth unresolved position or an unaffordable floor. No tuning or
   training on a failed menu. A feasible model still owes timing,
   protected service, replacement, access control and all nine goals.

Emit one compact `QOREDB_TUCK` structural result per debug/release run
with `schema`, `protocol_sha256`, `synthetic:true`, and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Compare its exact bytes. Separate variable
store-ID-dependent byte counts and packing choices from the pin.
