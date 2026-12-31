# Darn: can the last change tell Keel what to write next?

Labs `1eff5a66`. Keep [Keel](./keel.md)'s real transactions, one
exclusive Linux owner, trusted sync-honoring local filesystems, at
most eight new decisions and two verified payload copies. Keep
[Weft](weft.md)'s extent geometry, selected parent pins, complete
page hashes and durable journal. No provider action, deployment,
ordinary format change or silent conversion of an existing store.

## Difference and price to beat

Weft's 771-decision run wrote about 4.55 MB in 3,837 index images
and 0.40 MB of control data. A 28 B map on each changed page costs
107,436 B to write and again to verify. Its 8,823 page reads would
cost another 247,044 B. Thus seek more than 461,916 B of skipped
writes just to pay those three duties, before any control change,
extra commands, CPU or fallback. Even zero index writes leave
control work; no assumption of meeting the 2 PB 8 GB/s gate.
Test the write dependency, not a speedup inferred from file bytes.

* Never edit the selected bank. Adjacent **page** generations need
  not be consecutive root revisions. On a fresh pair publish a full
  page. On an inherited pair, compute differences from the checked
  selected page already used by the path-copy builder. The selected
  map describes the preceding transition, **not** durable evidence
  about the inactive file. Include both sets of differences in
  the overwrite. No lasting cache, edit log or extra lookup path.
  Define growth, shrinkage, regrowth and the last stripe.
* Use a 64 B prefix (Weft binding plus 224 change bits), 64 B
  body stripes with the last bit covering any remaining suffix.
  Coalesce overlapping transfer regions within 512 B sectors.
  Compare against complete paired writes, exact pre-read of the
  destination at charged cost and full writes with the same prefix.
  Preserve validated page identities across all strategies.
* An abandoned stage or damage can invalidate the skip prediction.
  Sync each touched extent, compare the **entire** candidate and
  verify its digest before selection. Refuse failed writes. If
  omitted bytes alone are wrong, allow at most one repair round
  with another force and complete readback. Repair only unselected
  storage, never use its contents as authority for the new image.
  A replaying reader needs only its selected page. Keep selected
  recovery bounded by [Weft's manifest](weft.md#switch-and-recovery).
* Unlike [Shuttle](shuttle.md) don't replace a global selector or
  save full before-images. Unlike [cloned repair](../architecture.md#d036--patch-private-clones-never-published-pieces)
  don't require filesystem cloning. Unlike [redo](../redo-compaction.md)
  don't make a committed reader depend on the old image or on replay.
  Include [alignment](line-share.md) separately from logical bytes.

## Falsifiers

Exercise exact equivalence to the ordinary store, guarded grouping,
nonwrites, branches, stable positions, moves, retries and consumer
ACKs. Include repeated page changes, splits and extent rollover.
Independently enumerate small update histories including abandoned
staging, test a case that needs the previous change, and interrupt
real file writes and repair in child processes. Challenge an omitted
stripe, damaged selected path and failed verification. Stop on an
unverified switch, hidden input, ninth unresolved decision, growing
chain or an unpaid bill.

Measure the same generated growth history and a fixed-population
rewrite case with identical grouping and logical validation. Report
reads, writes, proof and readback, changed ranges, retries, syncs,
physical file allocation, and 512 B and 4 KiB request sensitivities.
Compare total traffic as well as write bytes. Do not price a
positioned write as a device command or presume physical atomicity.
Keep both online storage profiles distinct. No tuning after failure.

Emit `QOREDB_DARN` compact JSON, `schema`, `protocol_sha256`,
`synthetic:true` and false `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized`. Require identical
structural reports across debug and release. Keep random-ID-dependent
bytes and allocation outside the pin, and retain previous pins.
