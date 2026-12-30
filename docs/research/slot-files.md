# Slot file boundary: checked directory and dense capsules

**Local file trial only.** This is the [slot protocol](slot-protocol.md)
FILE boundary, not the shared price model or a protected store. The
frozen protocol SHA-256 is
`b1403bbadd8bdc017e3c91960344a5ddff2fe1a3fe32afe8f73e896a91d3b636`.
The marker is `QOREDB_SLOT`, schema `qoredb-reference/slot/v1`;
`synthetic` is true. Qualification, timing, promotion and deployment
flags are false. [Price](slot.md) · [Replay](slot-replay.md).

## Fixture and minimum codec facts

[slot.rs](../../crates/reference/tests/slot.rs) uses the existing
reopened branched history and the generated 52 decisions: 36 main, 16
side, eight non-writes, 16 shared request IDs including main and side
`rq/0036`. It maps each seven-byte name injectively to 16 bytes with
nine zero prefix bytes, so `rq/0035`/`rq/0036` differ at the last byte;
a synthetic pair differing only at byte 15 also passes exact leaf
lookup. The ordinary inputs are checked against reopened
`outcome`/`branch_outcome`, all 52 exact retries, and 52 changed intents
refused by the ordinary store.

* **Leaf:** 512 B, branch-homogeneous header (scope, count, six zero
  bytes), then up to 21 sorted `(16 B full name, u64 ordinal)` entries
  (24 B each; 8 + 21×24 = 512). Full-width names must match on lookup.
* **Capsule:** 104 B fixed append at offset `(position−1)×104`:
  scope 1, name 16, 32 B binary intent hash, five u64 outcome/order
  fields (40 B), position 8, event count 2, conflict code+u32 (5).
  Encoding, decoding and 128 B receipt reassembly preserve every field
  for all 52 decisions.
* **Root:** 59 B fixed portion (`QSLOT001`, two 16 B identities,
  through, capsule length, leaf count, tail count), 57 B per
  leaf descriptor (scope, 16 B low name, page, 32 B digest), then up to
  four full capsules in the protected hot tail and a 32 B digest
  for every capsule sector. Sizes were 582 B (three cold leaves),
  686 B (decision 52 hot), and 639 B (four leaves). The reader
  binary-searches the low keys. It holds no all-ID table but the
  root itself grows with both files.
* **Files:** `directory.bin` append-only 512 B leaf pages;
  `capsules.bin` fixed capsules; two homes `a`/`b` each publish the
  current root through `stage` then rename under the trusted local
  `Gate` (selection digest and policy). Staging renames only after
  ordered-input validation. The builder is dropped before reopening.

## Actual-file result

`stage_cold` wrote 51 capsules (5,304 B) and three leaves (1,536 B),
validated them against ordered input, and published 582 B to both
homes. Fifty-one exact retries and changed intents were checked. A
negative for main `rq/0036`, a side hit and a pending leaf split were
held while read-only decision 52 entered the protected tail (686 B
root); the old miss, hit, split owner and home were refused
(`stale-root`, `stale`, `old-owner`). 52 lookup used zero cold leaf or
capsule sectors. Archiving 52 appended exactly 104 B (one capsule write
call), split the full 21-entry leaf into 11+11 pages, and retired its
old page logically; the first 5,304 capsule bytes were unchanged.
Recheck the old leaf against both replacements, retain every
off-path descriptor and verify the partial final sector before
appending. The 184 B prior suffix plus 104 B new capsule were read
back and sealed, not the entire log. The previous hot root could
still reopen and read its own sealed prefix before the switch.
All 52 final answers and 52 changed requests were checked. A separate
regression moved a low key left twice with two pending records,
including a capsule crossing a sector boundary.

| Item | Bytes / count |
|---|---:|
| Capsule file / padded / padding | 5,408 / 5,632 / 224 |
| Capsule writes (52 calls) | 5,408 |
| Directory file / live leaves / unreachable | 3,584 / 2,048 / 1,536 |
| Leaf writes (7 pages/calls) | 3,584 |
| Retired / abandoned pages | 1 / 2 (512 / 1,024 B) |
| Home root writes and readback | 5,092 / 5,092 |
| Startup root reads (all opens) | 8,983 |
| Verification reads | 28,472 |
| Prior bytes checked at append | 184 |
| Leaf lookup sectors / bytes | 293 / 150,016 |
| Capsule lookup sectors / bytes | 255 / 130,560 |
| Two-sector straddle reads | 41 (10 of 52 positions unique) |
| Total charged read bytes | 323,307 |
| Fault-section reads / writes | 32,469 / 34,657 |
| Fault artifact writes (total) | 33,379 |

Of 76 arbitrary absent probes (38 names × two branches), 74 leaf
sectors and **no capsule sectors** were read; two names fell below
the first key of their scope. All 22 entries survived the tested
overflow. Counters cover the 52-decision model including fault
handling. The ordinary Store oracle, test file snapshots, metadata
operations and separate regression are not service bytes. Sector
charges round up a short read; truncation is charged one fault unit.

## Refusal and fault evidence

All of these were exercised on actual temporary files and matched the
expected result: tampered home root (`stale`), policy change
(`denied`/`stale`), re-sealed omitted member (`omitted` after comparing
every leaf member with ordered input), valid pointer to a different
valid capsule (`wrong-out`), re-sealed changed capsule (`wrong-caps`),
truncated/missing capsules or directory (`trunc-caps`, `miss-caps`,
`miss-leaf`, `trunc-leaf`), corrupt leaf (`corrupt-leaf`), file loss
before release (`lost-bytes`), one lost home (reopen succeeds from the
survivor), and both homes lost (`miss-home`). The re-sealed faults
recomputed leaf/capsule seals and root digests; a digest alone did not
pass. Admission arithmetic accepted eight positions at covered cut 52
and refused the ninth at cut 51; ordinal and coverage wrap were
refused before wrap.

**Why counting entries is insufficient.** Move a high name and its
correct ordinal from the second leaf into spare space in the first.
Sort the leaves and re-seal both. Every member is present exactly once
and both low keys are unchanged. Lookup still goes to the second
leaf and would miss. Ordered validation now rejects overlapping
ranges. The test also rejects a split changing an unrelated descriptor,
same-size damage to the selected capsule and stale re-publication.

## Checks and limits

Same in Nushell and Bash:

```sh
direnv exec . cargo test --locked --offline -p qoredb-reference --test slot -- --test-threads 1 --nocapture
direnv exec . cargo clippy --locked --offline -p qoredb-reference --test slot -- -D warnings
```

The trial is one host, generated data, single trusted local gate and
simulated file loss. A refusal is not availability; no physical timing,
crash, election, coded retention (the separate spoke trial), engine
change or deployment is claimed. Publication assumes a trusted log of
unique ordered outcomes and a single non-rollback publisher, not an
atomic multi-home switch. The flat root is rewritten and loaded in
full; its `u16` leaf count is a fixture limit. The capsule seals
alone cost 32 B per 512 B of tape. The [optimistic price](slot.md)
gives away both that and the separator route. Retired and abandoned
pages remain allocated. This is not a funded directory, a complete
interrupted-append recovery protocol or a capacity claim.
