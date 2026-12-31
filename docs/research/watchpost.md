# Watchpost: an old valid backup needs an independent selection

**An exact external selection caught coherent rollbacks that local validation
and an external event head accepted.** It binds store identity, verified base,
generation, position and contents, and advances a monotone high-water mark.
Bare local validation accepted all three equal-feed variants; an event-head
witness accepted the old equal-feed generation and altered contents. The
selector refused them. Rolling back the local pair **and** the witness together
was accepted: without freshness held outside both, no selector can detect it.

Protocol: [watchpost-protocol.md](watchpost-protocol.md), SHA-256
`94adb426d2c45e2df424f9b5091e94fe30203b022a40a4612b5db99ef193607e`.
Synthetic single-owner, serial, test-only serialized snapshots under ordinary
`tempfile::tempdir()`. Not qualification evidence, promotion, deployment
authorization, an independent device, device-failure evidence or distributed
fencing. The witness is an explicit **trusted external witness** assumption.

Sources: [watchpost.rs](../../crates/engine/tests/watchpost.rs),
[fixture.rs](../../crates/engine/tests/watchpost/fixture.rs),
[wire.rs](../../crates/engine/tests/watchpost/wire.rs),
[controls.rs](../../crates/engine/tests/watchpost/controls.rs).

## Actual ordinary-store history and equal-feed pair

One ordinary store generated the seed write plus **10 ordered effects / 11
outcomes**: 4 committed writes (including seed), 1 conflict, 4 read-only
outcomes, 2 delivery ACKs, a lost-reply retry, guarded nonwrite retry and ACK
retries (**4 exact retry checks** all unchanged). There were **3 rotations**
(4 generations), one **base change**, and at most **5 unresolved decisions**
between selections. A separate ordinary-store check admitted eight
read-only outcomes, refused the ninth before commit, then admitted
it after advancing the selection. A nine-record image was refused.

Generation 1 and 2 came from the **actual store** and share store ID, event head
`2`, event count `3` and feed SHA-256, but generation 2 added a guarded
nonwrite decision and a delivery ACK at unchanged head. Their captured retry
registry digests and consumer checkpoints (`0` vs `1`) differ. Local validation
accepted both; an event-head witness built from generation 2 accepted both; the
exact selector refused generation 1 as stale. A resealed equal-feed alteration
with a fabricated outcome/checkpoint passed local validation and the event-head
control but the exact selector refused `contents`; a fabricated terminal
outcome similarly passed local validation and was refused by the selector.

## Selector, controls, enumeration and interruption

The selector checks exact fields directly (no selection walk): store,
`base_sha256` over the verified base snapshot, generation/high-water,
position (head/events/record count) and contents digest over feed digest,
retry digest, checkpoint, base, position and records. It rejects stale,
missing, damaged, inconsistent, future, non-advancing, mixed-tip/record and
wrong-content authority before serving and never falls back. **22 named refusal
controls** passed: missing/damaged files, schema/store/base/position/contents,
stale/future/authority, mixed records and tips, stale equal-feed generation,
altered contents and fabricated outcome, plus non-advancing update.

The **36-case independent enumeration** crossed old/current/mixed records,
old/current tips, old/current state and old/current/missing witness. The
construction-based oracle allowed only all-current with current witness (**1**)
and all-old with old witness (the coherent rollback limit, **1**); **34**
refused. With the current witness present, old coherent snapshots and every
mixed tip/record were refused.

Publication synced each temporary file, renamed it, then synced its
directory, snapshot before witness. **9 interruption boundaries** were stopped and
reopened: before snapshot, snapshot temp written/synced/renamed/dir-synced,
witness temp written/synced/renamed/dir-synced. Reopen ignored temp files,
kept the old selection valid while snapshot was absent or witness old, rejected
the unacknowledged new snapshot as future, and accepted it only after witness
rename; old snapshots then refused stale. Controlled stops are not process
death or power-loss tests; the pre-directory-sync witness rename case is visible
under a controlled reopen and carries no crash-durability claim.

## Marker, costs and evidence

The structural line is byte-identical in debug and release; SHA-256 of the
compact JSON after `QOREDB_WATCHPOST ` with no trailing newline is
`0fdd3651c7bd26a23d481db2df0d5d99f6626baaf507ff8f2bc903686f8a227e`.
`QOREDB_WATCHPOST_DETAIL` separates variable contents, costs and digests:
observed normal publication **10,361–10,401 bytes** across final debug/release
runs (varying with generated store ID) and **8 file + 8 directory syncs**; extra
interruption and rollback work **56,689–56,930 bytes**, **33 file + 29 directory
syncs** (total extra 62). These counts cover the selection files, not
ordinary store writes or setup. No variable bytes, store IDs or snapshot
digests are in the pin.

Commands from Labs, the same for Nushell and Bash:

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --test watchpost -- --nocapture --test-threads=1
direnv exec . cargo test --release -j 1 --locked --offline -p qoredb --test watchpost -- --nocapture --test-threads=1
direnv exec . cargo clippy -j 1 --locked --offline -p qoredb --test watchpost -- -D warnings
direnv exec . rustfmt --check --edition 2024 crates/engine/tests/watchpost.rs crates/engine/tests/watchpost/controls.rs crates/engine/tests/watchpost/fixture.rs crates/engine/tests/watchpost/wire.rs
```

The single test passed in debug and release. A current selection
refused the earlier generation **after** the latest local file was
removed. Restoring the old selection bytes as well changed that
refusal into acceptance, with no surviving way to distinguish the
old state from the last successful publication of that generation.

## Limits and precise gaps

A second directory on the same disk is **not** independent custody. This test
assumes a trustworthy external witness selection retained away from the local
pair and assumes the base snapshot digest is verified. If snapshot, records,
tip **and** witness all roll back to an older coherent state, the selector
accepts it (`simultaneous_rollback_accepted: 1`); detecting that needs
rollback-resistant freshness outside all rolled-back sources. The test proves
this limit rather than hiding it. No device, process-death, power-loss,
authentication, provenance or fencing guarantee is made; SHA-256 detects
change, not authority. Serialized snapshots are test-only metadata carrying
digests of actual generated store state, not production format; validation
does not replay the whole store from snapshot bytes, and fixture capture reads
the entire feed and the fixture's known request IDs, so its work grows
with history. Selection reads at most 64 KiB per file, with at most
eight records in a candidate. Only one writable
ordinary store was open at a time; selector snapshots are serialized files,
not second store opens. No production file, API, service or cost/throughput
claim is changed or inferred.
