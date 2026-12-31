# Tenon: one membership copy of a boundary

Labs `aac957d4`, 2026-12-31. [Protocol](tenon-protocol.md) ·
[File trial](../../crates/reference/tests/tenon.rs) ·
[Pitch](pitch.md) · [Spool](spool.md) · [Shuttle](shuttle.md) ·
[Replay](tenon-replay.md).

**The minimum can answer a retry without the leaf body.** A 64 B selected
pivot file holds the true minimum suffix and full u64 ordinal; a
separate selected residual file holds up to seven unordered slots.
An equality lookup reads pivot and tape but no residual body. An
interior miss reads the residual unless the residual set is empty.
The trusted in-process gate selects leaves from resident minima and
charges them as retained state and per-lookup route bytes; no global
selector or owner file is rewritten and no unrelated body is read.
There is one logical membership entry, not one physical copy of
every bit. The gate caches the pivot, and the immutable ordered
answer retains the full name independently. “Tape” below is this
ordered answer file, never physical tape.

## What ran

The test reuses the Shuttle imports (`shoal`, `crossbar`, `anchors`),
107 ordinary decisions, two scopes, 32-bit prefixes and 96-bit
suffixes, exact 96 B sealed tape answers, and Shuttle `b=8,d=2`
right-tie placement. Each leaf has immutable generation-named pivot
and residual files. A pivot transition demotes the old pivot into
the freed extreme residual slot; residual order is never re-sorted.
Re-derive the placement from the authoritative input and selected
predecessor. A [separate set check](../../crates/reference/tests/tenon/delta.rs)
then compares scoped identities and ordinals without using that
placement algorithm, including a predecessor whose upper edge
shrinks. Check all unchanged references, generation, policy and
canonical lengths. Write immutable staged files, sync and read back
before selection. The gate still copies the touched prefix's route
vector in memory. It is neither a constant-time route nor a
persisted directory.

## Ordinary work (107 decisions)

| Meter | Count / bytes |
|---|---:|
| Logical changed pivots / residuals | 28 / 108 |
| Pivot file writes / readback | 28 / 1,792 B each way |
| Residual file writes / readback | 108 / 12,896 B each way |
| Tape record + seal writes / readback | 107 / 13,696 B each way |
| Derivation pivot / residual reads | 119 / 105 (7,616 / 12,480 B) |
| Validation sets / members | 107 / 1,257 |
| Validation pivot / residual reads | 343 / 221 (48,804 B total) |
| Retired files / bytes | 108 / 11,484 B |
| Selected files after 107 | 28 (14 pivot, 14 residual), 14 leaves, 2 routes |
| Retained gate fields | 7,047 B (tape pins 4,280; pivot pins 1,204; residual pins 1,204; minimum, ID and count 322; keys 10; scalars 27) |

A populated interior miss read a 64 B pivot and 72 B residual, no
tape; an empty prefix miss read no file or tape. Route minima were
charged at 20 B per leaf (12 leaves = 240 B logical for that
negative). Equality without the residual body, withheld and damaged
evidence, stale miss at read-only decision 52 (heads main 32/side 20),
denied/regranted readers, 107 exact retries with zero writes, 107
changed intents refused, 16 shared suffixes across scopes, cold
reopen with zero data-file reads and all 107 tape-only ordinal replays
passed. The gate remains live across reopen. Field bytes exclude
container overhead. The proof is a trusted digest pin per selected
file or ordered record. These pins are not a free assumption at scale.

## Format, edges and Pitch witness

Pivot files are 64 B; residual files are 32 B + 20 B per slot (max
172 B). Zero ordinals, duplicates, misplaced boundaries, bad lengths
and noncanonical padding are refused; `u64::MAX` admits. Eight scoped
cases cover both scopes, high 0/`u32::MAX`, zero/all-one suffixes,
three equal-suffix groups, head-minimum change and repeated births
(4 leaves, 3 births after the first).

Pitch starts `[8,1,8,8,8,1]`. Seven immediate right shifts produced
**35 logical changes (14 pivots + 21 residuals)**, 14 pivot and 21
residual file writes (4,088 B), and 7 tape appends. The left update
made 5 changes (2 pivots + 3 residuals), 2 pivot and 3 residual
files. A single grouped final image of the seven right shifts, group
size 7 <= 8, produced **23 logical changes (2 pivots + 21 residuals)**
with only 2 pivot and 3 residual files (644 B), leaving three
neighbor leaves' pins unchanged and matching the immediate final
member set exactly (41 rows verified both directions; tape 3,936 B).
Residual-only leaf changes kept the pivot pin unchanged. The grouped
log and seals match the exact prefix of the immediate files.

**Batching won; promotion alone didn't.** Give a duplicate-minimum
control free residual order. Compare the full identity/position sets
before and after each switch, preserving every common member. With
seven immediate moves the control changes 21 full slots and 14
12 B keys, or 588 B. Promotion changes 35 full 20 B records, or
700 B. Grouping the same seven changes gives 444 B versus 460 B.
These are **logical changed fields**, not file sizes or readback.
Dropping a duplicate from stock reduces the name scan, but each
demotion now needs a position too. [Rake](rake.md) limits how
often those demotions can be combined; [Lintel](lintel.md) counts
the cost of answering from memory.

## Faults, interruptions and limits

Revocation, regrant, stale proposal and re-sealed duplicate, omitted,
wrong-position, misplaced-boundary, noncanonical and wrong-input
proposals wrote nothing before selection. Withholding a pivot gave
`miss-pivot`; withholding a residual still answered equality but
blocked hit and interior miss with `miss-residual`. Damage gave
`pivot-proof`, `residual-proof`, `tape-seal`; empty-residual interior
miss was negative.

Before-switch recovery rolled back one abandoned 152 B file and
truncated 128 B of tape. After-switch recovery validated 364 B,
including the unchanged pivot of the affected leaf. It retired one
152 B old file and kept the gate dirty when the seal, new body or
retained pivot was missing or bad. Other leaves are checked on use,
not scanned on recovery. Ninth reserve/submit refused at 8
reservations; release underflow and a nine-member group were refused;
releasing one admitted ordinal 1 with seven still reserved.

Caps: `b=8,d=2`, 7 residuals, 64 leaves and at most 512 members
**per prefix**, 8 front
reservations, 8-member groups, full 64-bit ordinal, file range
`u64::MAX/96 = 192,153,584,101,141,162` before OS limits. The separate
capacity arm filled 64 leaves in groups of eight. The next birth
refused without writing or consuming an ordinal. Another prefix then
accepted ordinal 513 and all 513 decisions matched in both directions
after reopen. This is a limit test, not a strategy to require different
IDs from the application. A real expansion still needs a verified
subdivision, reassignable pins and offset rollover. The in-process gate is not
persisted; this is a bounded generated file trial, not device timing,
durability, election or production evidence. `QOREDB_TENON` emits
schema `qoredb-reference/tenon/v1`, protocol digest, false timing,
promotion, qualification and deployment flags, and identical compact
bytes in both profiles.
