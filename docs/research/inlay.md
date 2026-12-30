# Inlay: owners share the write, not the lookup authority

**Yes in the bounded file trial.** On the same generated sequence
and flush schedule, packing unrelated owners together cut membership
page writes from **47 to 24**. The largest shared page had five
owners. Every decision survived an address-width change with the
original ordered bytes intact. The saving did **not** halve total
writes: the full small directory still dominates this implementation.

[Protocol](inlay-protocol.md) · [File trial](../../crates/reference/tests/inlay.rs) ·
[Crowding](crowding.md) · [Reverse-routing bound](tandem.md) ·
[Replay](inlay-replay.md)

## Two slices and one decision

Use the [Bobbin](bobbin.md) decision shape, 107 ordinary submissions
including eight nonwrites and 16 request IDs used on both branches.
The scope is one authorized domain; no sharing of names between
organizations. These fixture keys have a scope byte and seven printable
ID bytes inside a 16 B field. The [placement transform](../../crates/reference/tests/inlay/codec.rs)
itself is reversible on **all** 128 bits. As a big-endian integer:

```
y = x XOR 2^127 XOR ((x AND 3) << 91)
```

Applying it twice restores `x`. Split `y` at 32 or 37 high bits.
Keep this prefix in the owner directory and the remainder in 12 B
(canonical zero high bits at width 37). The other six bytes in each
slot are a nonzero absolute ordinal. An 8 B page number and 28 slots
fill 512 B. Never compare a suffix outside its selected range. The
branch pairs deliberately collide in their remainders.

An [owner](../../crates/reference/tests/inlay/owner.rs) may select
at most two contiguous slices in chronological slot order. If only
one exists, keep it and append a second. Thereafter rewrite just the
second plus new entries if they fit; otherwise repack that owner.
Use first-fit across changed slices. The private control uses one
page per output slice. A partially obsolete shared page remains
whole: dead entries below its original fill and never-used padding
are different costs.

At decision 51 split both 32-bit parents into 37-bit prefixes,
before accepting position 52. Keep the original `(32,32)` owner
and local-rank handles in the first **4,488 B** of the ordered
tape. For each old owner store five bits per member identifying
its child in old rank order (32 B packed across both parents).
The child rank counts earlier equal labels. Selecting the same
occurrence in the vector gives the inverse. Check all 51 both
ways. New answers use `(37,27)`. One 88 B answer carries the
handle and all 80 other bytes, not a second name. A name hit checks
the tape handle against the exact selected slot. An ordinal read
checks the stored ordinal and reconstructs the original full name.

## The switch

The [publisher](../../crates/reference/tests/inlay/store.rs) checks a
trusted local pin and policy generation. A new name is checked
against both the bounded front and current slices before admission.
[Transition validation](../../crates/reference/tests/inlay/admit.rs)
checks every new slice against just the changed inputs and front,
retains equal prefix slices and unmodified neighbors, and verifies
each new tape handle. The [tape](../../crates/reference/tests/inlay/tape.rs)
checks the prior partial sector on extension and charges seals for
all sectors. A full check of both orders is required at the one-time
format split. That is **not** free incremental format migration.

After writing and checking the inactive slot, switch the selected
pointer. Retire the difference of the two live page sets, not all
pages mentioned by a changed owner. [Reopen](../../crates/reference/tests/inlay/disk.rs)
uses the selected directory, a trusted pin, a bounded retirement
list, allocator high-water mark and tape length. Neither a directory
listing nor a full tape scan supplies a lookup. Readers copy results
within the serialized gate; old physical views are fenced, not retained.
One interrupted attempt before selection abandoned one page and
704 B of tape. After selection the successor reopened and cleanup
completed. No recovery after losing the trusted selector is claimed.

## Matched clean runs

| File work | Mixed | Private |
|---|---:|---:|
| Selections after genesis / flushes | 125 / 17 | 125 / 17 |
| Page writes / bytes | 24 / 12,288 | 47 / 24,064 |
| Pages retired / final | 19 / 5 | 35 / 12 |
| Peak coexisting pages | 7 | 16 |
| Tape writes, bytes | 9,416 | 9,416 |
| Serialized directory payload, bytes | 410,084 | 406,956 |
| Metadata writes including directory, bytes | 420,946 | 417,818 |
| Total page + tape + metadata writes, bytes | 442,650 | 451,298 |
| Page reads including split audit, bytes | 150,016 | 153,088 |
| Tape reads including validation, bytes | 83,896 | 83,896 |
| Selector readback, bytes | 420,794 | 417,666 |

Both checked 6,694 decisions in each direction across **every**
successful switch, metered separately. Both rewrote 29 second slices
and repacked one overflowing tail. The extra 3,128 B of metadata
offset part of the 11,776 B page saving. Metadata includes the
allocator, serialized slots and selector writes, not filesystem
internals. Peak pages count both generations before retirement.
Allow two slot files and one temporary slot per directory (maximum
observed slot 5,991 B), in addition to tape and pages.

## Interruptions and boundaries

The separate fault run wrote 25 pages including the abandoned one.
Three of five final pages were shared, with 107 live, nine dead
and 24 unused slots in total. The final directory payload was
4,326 B including 608 B of tape seals before text encoding.
A co-resident remained readable when the other owner rewrote its
tail. A second-slice change succeeded with every other live page
physically withheld during flush. A damaged required input refused.
The update paid for its earlier fresh-name probes; withholding
started **after** admission.

The read-only main decision at 52 invalidated a miss at identical
feed heads. The side hit remained distinct. Lost-reply replay wrote
nothing. Changed intent, stale owner, revoked and regranted reader,
resealed substitutions, omission, overlaps, bad translations, changed
post-split tape bytes and a missing page on a negative all refused.
Reopen checks the pin and lengths, **not** the health of every sector:
both dependent lookup directions and the full audit rejected the
damaged answer. [Staged split challenges](../../crates/reference/tests/inlay/split.rs)
also rejected a stale output page, changed child label, hidden slot
and reassigned name with valid page seals and an unchanged ordinal.
All 76 negatives reached populated owners, read one or two membership
pages and no tape. A separate full-owner trial admitted 56 names and
refused the 57th before changing selection. The eighth unresolved
position fits; the ninth does not.

This model caps the front at eight, directory at 16 owner records,
history at 256 positions and cleanup at 32 unselected page IDs.
The full manifest and retirement comparison still scale with owner
and seal counts. There is no power-loss, multi-writer, erasure,
independent placement, timing or qualification result. Keep the
exact local delta and handle checks as controls. The next expansion
must pay for another remap or a different lookup mechanism.
