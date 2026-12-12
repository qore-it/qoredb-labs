# Packed immutable unit proof

**Decision:** can a sealed history interval use one bounded pack per unit
without changing logical identities, requiring a whole-pack point read,
or creating a second commit authority?

The experiment packs a closed consecutive range (2–32 transactions, up to
16 MiB of encoded data) for one routing unit. The active tail is never
packed. Verify the existing fragment checksums, then write and sync a
checksummed pack and atomically switch its locators in the same catalog.
Lookup uses an offset and length with the existing fragment checksum.
Relocation verifies the whole pack before it switches all its locators
to the alternate directory. Preserve both prior generations for readers;
do not test unsafe live reclamation.

## Pass conditions

1. Abort real processes after the seal or relocation copy is durable
   but before its catalog update, and after the catalog update but before
   caller return. In both recovery modes a reopen must select a complete
   old or new layout. The logical head, cuts, feed and retry receipts
   must not change. The same operation can be retried without duplicating
   or overwriting a published pack.
2. Use the existing point, feed, range, retry and audit contract. Retain
   the old catalog snapshot across a locator update. After all handles
   close, remove obsolete test copies to prove reads actually use the
   published pack and then its new placement.
3. A point lookup verifies only the selected transaction's coded
   fragments, not the rest of the pack. Referenced damage must fail
   closed even when the old loose copy still exists.

Keep payload small. A pass supports reducing filesystem fan-out without
changing the local publication protocol. It does not bound catalog
repair, prove automatic reclamation, or choose a production pack size.

The experimental `two_unit::seal(&mut store, first, last, unit)` publishes
the pack. `two_unit::relocate(&mut store, sequence, unit)` moves the whole
pack containing that fragment when packed. Point reads verify the selected
slice, not bytes elsewhere in the file. The whole-pack digest is checked
when revalidating a seal or moving a pack. Use the current experimental
reader for packed stores; the default one-file format is unchanged.

```sh
ulimit -c 0
cargo test -p qoredb --locked --offline --lib two_unit::packs::tests -- --nocapture
```

## Observed result

**Seal and relocation passed all eight process-abort cases.** Each operation
ran before and after catalog publication in both Scan and AllocatorSnapshot.
Before publication, reopen used the old layout and a retry published the
change. After publication, reopen used the new layout and the retry did
nothing. The head stayed at four transactions and the original receipts,
cuts and reads agreed with the one-file reference.

The old catalog snapshot still served its old references after each switch.
After closing all handles, the test removed obsolete loose fragments and the
old pack and verified reads through the relocated pack. A post-seal tombstone
also found its packed prior-live version. This does not authorize reclamation
while readers are live.

Two small packs held 850 bytes. The selected transactions read **396 or
446 bytes in two slices**, not all 850 bytes. Damaging the second slice
left the first readable and made the damaged transaction fail closed even
with its loose copy retained.

Keep the packed layout as an opt-in prototype. It lowers the number of
referenced payload files, not the cost of [catalog repair](catalog-recovery.md).
The [renewal model](research/renewal-003.md) studies a different design:
stable logical locators and tracked physical borrows. Its result does not
change the requirement to keep old packs here.
