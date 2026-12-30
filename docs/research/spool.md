# Spool: factored exact-ID file trial

Labs `db19041f`, 2026-12-30. [Protocol](spool-protocol.md) ·
[Heddle layout](heddle.md) ·
[File test](../../crates/reference/tests/spool.rs) ·
[Price](notch.md) · [Replay](spool-replay.md).

**The directory can supply four ID bytes without losing exact lookup.**
One checked prefix owner keeps
exact 96-bit suffix names, Heddle mixed tiles, Shuttle `b=8,d=2` carries and
96 B sealed answers, including a 48-to-64-bit owner recode. The COW owner
write and independent Merkle proof remain the large costs; this is not a
service, durability, privacy or production claim.

## What ran

The test uses the Shuttle fixture imports (`shoal`, `crossbar`, `anchors`),
107 ordinary decisions, two scopes and separate high-32-bit owner cases. Each
`(scope, high32)` owner is one immutable file. The trusted in-process gate
maps the prefix to a relative file address, digest, chunk count, byte length
and owner generation, plus one monotone generation, shared policy counter,
reservation counter and per-answer 32 B tape pins. It holds a selected
pin per occupied owner plus one global staged owner. A switch does
not rewrite the global map. It **does** scan and replace the complete
touched owner; the size limit is a real restriction, not a paging strategy.

Owner files contain a 32 B header, 16 B leaf descriptors (explicit occupancy
mask and minimum suffix cut), two Heddle tiles per leaf, and a complete
Merkle tree over 8 B data lines. Updates write and read back the entire
touched owner COW, retire the previous file, append/read back 96 B tape and
32 B seal, and validate the old and proposed decoded sets, positions, prefix,
cuts and route independently before selection. Narrow tiles are 72 B/9 lines
(7 name-bearing lines); wide tiles are 80 B/10 lines (6 name-bearing lines,
4x12 suffix then 4x8 little-endian ordinals). Names are big-endian suffix
first-8/last-4; occupancy uses the mask, never a zero-name sentinel. Monotone
width/prefix fields prevent blind reinterpretation.

## Measured file work (ordinary, 107 decisions)

| Meter | Bytes / count |
|---|---:|
| Owner COW writes / readback | 1,157,792 / 1,157,792 (107 files) |
| Owner full reads for derivation | 1,134,816 |
| Validation owner reads | 1,134,816 (107 sets, 4,322 members) |
| Retired owner bytes / files | 1,134,816 / 105 |
| Tape record + seal write / readback | 13,696 / 13,696 (107 appends) |
| Sum of old + new owner bytes across switches | 2,292,608 |
| Largest simultaneous old + new owner pair | 36,800 |
| Populated name miss | header 224 B, 14 name lines (112 B), proof 640 B, 0 position-only lines, 0 tape |
| Empty prefix miss | 0 owner, header, proof or tape bytes |
| Ordinary gate retained state | 4,489 B (2 owner pins 182 B, 107 tape pins 4,280 B, scalars 27 B) |

The populated miss never read position-only lines or tape. Reads
[combine sibling hashes](../../crates/reference/tests/spool/store.rs)
inside each projection. Separate proof paths would take 10,752 B.
Header work includes all of this owner's descriptors. The projected
read is 976 B in total, not a 112 B storage service. Moving every owner
file aside still replayed all 107 ordinals from the sealed tape. Stale miss at
decision 52 (heads unchanged at main 32 / side 20), stale reader, 107
changed intents refused, 107 exact retries without writes, shared suffixes across scopes, cold reopen without
builder state and tape-only replay all matched.

## Layout, carry and expansion

* Heddle byte round trips: 14; isolated line touches: 24 (3 per slot in both
  widths); all-zero suffix with nonzero ordinal and mask accepted. Numeric
  boundary separately rejects 2^48 narrow ordinal and accepts `u64::MAX` wide;
  this is a calculation test, not built data.
* Scoped cases: 8 across high32 0, 1, 2 and `u32::MAX`, both scopes, including
  all-zero/all-one names and 4 equal suffixes across owners/scopes.
* Pitch growth reproduced occupancy `[8,1,8,8,8,1]`; all 8 follow-up updates
  used two-step carries (7 right, 1 left), reached 6 leaves (third leaf and
  beyond) and rechecked 744 directions.
* Recode: owner A narrow→wide and owner C narrow→wide with owner B offline and
  restored narrow. Tape bytes stayed identical (2,208 B records + 736 B seals;
  zero tape writes); wide populated miss read 12 name lines (96 B), header
   64 B, proof 480 B versus 3,840 B unshared, 0 position-only/tape.
   This is a smaller owner, not a matched speedup. Old readers returned `stale-selector`.
* Interrupted recode: before switch recovered `RolledBack` (abandoned 2,272 B);
   after switch recovered `ValidatedAfter` (re-read 2,272 B plus the
   last 128 B tape record and seal, retired 2,272 B).
   Both left tape unchanged; old pins could not release. Then append
   three more decisions to each of a wide and a narrow owner.
   The old tape prefix stayed identical; both directions matched
   all 29 decisions on reopen.
* Changes: revocation/regrant denied or marked old-owner as expected; missing
  owner gave `miss-owner` while ordinal replay worked; damaged owner gave
  `owner-proof`; damaged tape gave `tape-seal`; re-sealed wrong prefix,
   omitted member, noncanonical extra padding and wrong position were refused with zero writes and clean
  gate; interrupted insert rolled back (2,272 B abandoned, 128 B tape
  truncated) or completed after-switch recovery; ninth reserve and submit
   were refused at 8 reservations, releasing one admitted ordinal 1.
   Invalid or short tape seals after selection kept the gate dirty.
   Recovery checks exact lengths and the tail, not every earlier record.

## Retained state and caps

`owners_bytes` counts per pin: 5 B prefix key + 8 B generation + relative
address bytes (34 B filename) + 32 B digest + 4 B chunk count + 8 B byte
length; `tape_pins_bytes` is 40 B per committed ordinal (8 B ordinal + 32 B
seal); `staged_bytes` includes one prefix, old and new pins, tape pin if any,
two presence tags and committed flag (220 B on the interrupted insertion,
180 B on recode); `scalar_bytes` = 27 B (generation, policy, through,
reserved, allowed, dirty). Rc/RefCell/BTreeMap container overhead, the
in-memory tempdir `PathBuf` and filesystem metadata are not included in the
reported byte count. Trusted state is in-process only.

Fixed caps: `b=8,d=2`, four slots/tile, a scope byte and 32-bit prefix, 96-bit
suffix, 96 B answer, 72/80 B tiles, 48/64-bit ordinals, 64 leaves per owner,
8 front reservations. Witnesses use 107 ordinary decisions, 23 recode rows
and small synthetic owners; no PB allocation is made.

## Limits and checks

The file is written whole on each touched-owner change, so the trial meters
COW replacement, not isolated in-place writes. The file cap permits
at most 512 members per prefix, possibly fewer under fragmentation.
The in-memory format check encoded and decoded 512 ascending
members in 147,424 B, then refused 513 in that owner. This boundary
check did not perform 512 file switches.
The 64-bit physical tape offset binds before the wide ordinal runs out.
A real expansion must supply owner subdivision, checked tape segmentation
and bounded proof renewal while keeping the same logical positions.
No device latency,
power loss, concurrent writer, election, independent failure, erasure,
privacy or production API is tested; the trusted gate is not persisted.
`QOREDB_SPOOL` emits schema `qoredb-reference/spool/v1`, both protocol
digests, and all false timing/qualification/promotion/deployment flags.
