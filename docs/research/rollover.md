# Can one event source survive capacity and format rollover?

**The old cursor survived every tested expansion.** A logical position and
resume token depend only on the permanent domain and a variable-width
ordinal. A persistent radix selector points an old position at a
new local path and a second encoding through path-copied pages and a small
root. The original pin, lagging cursor, request identities and whole ordered
transactions survive growth to 257 units, root-level increases, relocation,
failed switches and predecessor retirement. The flat selector remains as a
paid full-rewrite control. No ordinary engine format, verifier, store or client
is changed.

[Frozen plan](rollover-protocol.md) · [Model](../../crates/reference/tests/rollover.rs)
· [Routing limit](run-labels.md) · [Replay](expansion-replay.md)

## Persistent radix selector

One permanent domain, 12 base transactions extended to 771 ordered records in
257 immutable fixed-run packs of three. The initial pack is `v1-text`; added
packs are `v2-binary`; the relocated original pack becomes `v2-binary`. The
radix is 4. Nodes are immutable files bound in their header to domain, level
and prefix; each child stores path, byte length and file digest. A level-1
leaf binds a segment to format, path, file digest, logical digest, byte length
and record count. The root metadata is one small file binding domain, revision,
height, segment/record counts, root path, digest and byte length.

An update reads only the old path, copies the changed nodes along that path
(adding a new root level when capacity crosses 4^height), seals the new leaf
and page digests, then verifies the candidate path and logical records before
an atomic root switch. [Check the old and new paths](../../crates/reference/tests/rollover/transition.rs)
against the selected predecessor. A switch must leave every off-path
child identical and preserve the logical digest on a replacement.
Node and unit creation refuses overwrite; abandoned attempts keep
their own files. A separate test rejects a fresh root omitting its
neighbour, a stale publication and reuse of a unit filename. A staged root
is never selected, and an interrupted add or replace recovers using only the
prior small root. The original pack is relocated from `tunits/u-0000.v1` to
`tunits/moved/u-0000.v2`; the predecessor is retired after the switch.

The first reader saved its two-transaction pin and a serialized cursor
after the first transaction. After growth, relocation and retirement,
[resuming that cursor](../../crates/reference/tests/rollover/replay.rs)
matched all **770 remaining transactions in 257 pages**, at most
three per page. Each page read one unit plus its selector path.
Nothing in the token identified a physical generation.

### Cold root and bounded lookups

Each fresh reopen read only `tree/root`: one root read and zero node or unit
reads. Each cold first and last lookup read the root plus the bounded path of
height pages and one addressed unit; no directory scan or retained builder.
`added_units` is growth beyond the initial pack.

| Added | Units | Height | Root B | Flat selector B | Incremental metadata B | First nodes / total reads / total B | Last nodes / total reads / total B |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 0 | 1 | 1 | 86 | 87 | 209 | 1 / 3 / 377 | 1 / 3 / 377 |
| 4 | 5 | 2 | 87 | 303 | 1,705 | 2 / 4 / 776 | 2 / 4 / 518 |
| 16 | 17 | 3 | 88 | 951 | 8,202 | 3 / 5 / 1,028 | 3 / 5 / 612 |
| 32 | 33 | 3 | 88 | 1,815 | 18,832 | 3 / 5 / 1,082 | 3 / 5 / 666 |
| 64 | 65 | 4 | 89 | 3,543 | 42,459 | 4 / 6 / 1,281 | 4 / 6 / 712 |
| 128 | 129 | 4 | 92 | 7,002 | 95,797 | 4 / 6 / 1,341 | 4 / 6 / 781 |
| 256 | 257 | 5 | 92 | 14,042 | 215,100 | 5 / 7 / 1,544 | 5 / 7 / 820 |

The four root-level increases occur at segment 4 (height 2, 5 units), segment
16 (height 3, 17 units), segment 64 (height 4, 65 units) and segment 256
(height 5, 257 units). Before relocation the cold root is 92 B versus a 14,042 B
flat selector; first and last lookups read 5 path pages plus one unit page.
The flat control's four slots are exactly filled and segment 4 is its first
`FixedCapacityFull` refusal; it remains a 4-unit paid rewrite control and does
not represent the 257-unit growth path.

### Work, comparison and negative evidence

Growth wrote 945 node pages, 257 selected root metadata files plus 1 staged root
of 88 B for the interrupted add, 257 unit files and 45,297 unit bytes. Growth
selector metadata was 215,100 B total (191,773 node bytes + 23,239 root bytes +
88 staged root bytes); tree growth bytes written were 260,397 B.
Verifying growth read 23,147 B of roots, 705,943 B of nodes and
45,297 B of units. Over the same revisions, serializing the flat
selector in full would total 1,807,388 B; a separate extreme of
rewriting all units would cost 5,799,873 B. Neither is a measured
speedup. Including failed staging, relocation and staged roots,
the tree writer emitted 263,522 B (217,887 B metadata) including
182 B of unselected roots and 955 node pages. Fault injection and
oracle work are not service. Old node pages remain on disk.

Tree checks include: 7 cold opens, 7 first and 7 last lookups, 1 interrupted
add (prior revision 32, staged 33), 1 interrupted replacement before switch
and 1 after switch (prior 257, staged 258), 2 unselected-not-adopted checks,
1 tampered fresh-digest refusal (`ContentMismatch`, root revision 257 unchanged
after attempted 258), 2 exact request retries, 1 changed-intent refusal, 3 pin
checks, 1 full cursor replay and 2 relocated-pin/cursor checks, 1 retirement,
5 restarts, stale and caught-up tokens, foreign domain refusal, missing
selected-file refusal and corrupted selected-file refusal. A missing selected
file is an explicit refusal, not false absence.

## Flat paid control and earlier negatives

The flat selector rewrites every entry at revision (`flat-full-rewrite`,
4 units, 12 records, revisions 1-5). It keeps the earlier evidence: corrupted,
missing, gapped and swapped failed switches; interrupts before/after selection;
predecessor retirement; mixed V1/V2 reads; 171 continuity records, 9 full
replays, 9 cursor resumes, 9 pin/latest views, 17 exact request retries and 17
changed-intent refusals. Its selector bytes are 85, 137, 189, 241 for 1-4 units
and its separate V1/V2 replacement checks are unchanged. Codec checks cover
canonical variable-width carries, ordering and the artificial `u64::MAX + 1`
boundary (round-trip and checked route only; `existing_client_claim: false`).

## Finite limits and scope

- **Retry scan:** request lookup has no index and scans addressed packs in
  order. A retry for the last request scanned 257 segments and 771 records:
  1 root read (94 B), 1,285 node reads (335,584 B), 257 unit reads (45,296 B),
  1,285 path steps, 1,543 file reads and 380,974 bytes total. Early request
  scans read 1 segment/record: 5 node reads, 1 unit read, 7 file reads and
  1,563 bytes. An added ID index would itself grow metadata and must be paid.
- **Selector growth:** root metadata stays small and height grows
  logarithmically, while every update writes a bounded path of new node pages
  and leaves unreachable old pages on disk until separate collection. No free
  directory, alias, private oracle or offloaded global restart is assumed; the
  harness oracle is not a runtime lookup channel.
- **Address width:** the variable-length codec uses 128-bit ordinals;
  the root still has checked 64-bit segment, record and revision
  counters. Crossing `u64` in the codec is **not** a history of that
  size. A further transition is needed before those fields exhaust.
- **Scope:** deterministic synthetic files with one trusted writer and
  trusted current root, not a rollback-resistant authority. Tree writes
  sync files and directories; interruption is simulated. No crash, power-cut, device,
  concurrency, service timing, fault-domain, physical qualification, promotion
  or deployment is established.

Reproduce from the repository root in the project environment (same in Nushell and Bash):
`direnv exec . cargo test --locked --offline -p qoredb-reference --test rollover -- --nocapture`
and the same with `--release`; strict clippy is
`direnv exec . cargo clippy --locked --offline -p qoredb-reference --test rollover -- -D warnings`.
Both debug and release emit one identical `QOREDB_ROLLOVER` compact JSON line.
