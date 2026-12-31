# Towline: replaying all the writes lost three decisions

**Reject event-only recovery.** A matching feed missed two read-only
outcomes and one conflict. A separate ordered record of every decision
was sufficient in this fixture. The test starts with an ordinary
closed backup, not [Stillwater](stillwater.md)'s live image. It does
not demonstrate a continuous backup system.

Protocol: [towline-protocol.md](towline-protocol.md), SHA-256
`71a042487ed252ce8799d423a1cb07b385107e0c037c1db8d3a138c133e39d17`.
Synthetic single-owner, serial main-only, tiny disposable stores from ordinary
`tempfile::tempdir()`. Not qualification evidence, promotion, deployment
authorization, a production format, or a pre-ACK durability claim.

Sources: [towline.rs](../../crates/engine/tests/towline.rs),
[fixture.rs](../../crates/engine/tests/towline/fixture.rs),
[wire.rs](../../crates/engine/tests/towline/wire.rs),
[replay.rs](../../crates/engine/tests/towline/replay.rs),
[controls.rs](../../crates/engine/tests/towline/controls.rs).

## Fixture and positive comparison

One closed verified base package (`head=1`, `events=1`) precedes six ordered guarded
decisions (`head=4`, `events=5`, terminal):
1. `g1-multi`: committed two-event write.
2. `g2-read-only`: `Head` guard at the then-current head, read-only.
3. `g3-conflict`: conflicting `Absent` guard, no write.
4. `g4-change`: committed deletion; subsequent write changes what a missing
   `g2-read-only` retry sees.
5. `g5-lost-reply`: simulate an uncertain reply by resubmitting the
   same write after success. The source returned the same outcome
   without another event. No network failure was injected.
6. `g6-final-nonwrite`: read-only at unchanged head `4`.

Each record carries the original full request, base cut, SHA-256 intent over
cut+request, and source guarded outcome. The journal is encoded with 32-hex store
IDs and written to a disposable file as one record per line; the positive comparison
re-reads and decodes that exact journal file rather than using captured in-memory
records for recovery fields. Separate fixture values retain base identity/package
binding (`StoreInfo`, base cut, package SHA-256/physical bytes) and terminal binding
(record count, encoded bytes, inventory SHA-256, terminal `StoreInfo`, full-feed
SHA-256). Both profiles encode **6 records / 3,054 bytes**: **3 writes / 1,629
bytes** and **3 nonwrites / 1,425 bytes** (read-only, conflict, final read-only).

**Feed-only recovery** was given every original committed intent on a fresh base
restore. It matched the source store identity/counters (`StoreInfo`) and entire
feed exactly, but lost durable decisions `g2-read-only`, `g3-conflict`, and
`g6-final-nonwrite`. Retrying `g2-read-only` on the feed-only store changed its
answer from `ReadOnly` to `Conflict` (`checked_through=4` vs source `2`); the
source retry remained the durable `ReadOnly`. Matching events can therefore omit
acknowledged non-event decisions and change a retry.

**Guarded inventory replay** restored source identity/counters, whole feed, every
outcome lookup, and unchanged retries for the lost reply and nonwrite. After an
interruption following record 3 (drop/reopen), replay restarted from the beginning
with no duplicate event or changed terminal state. Independent outcome/registry
checks ran after reopen.

## Marker and post-prefix hash

The successful interrupted-replay test emits after its checks, on its own line:

```
QOREDB_TOWLINE {"checked":6,"deployment_authorized":false,"hardware_timing":false,"head":4,"nonwrites":3,"promotion":false,"protocol_sha256":"71a042487ed252ce8799d423a1cb07b385107e0c037c1db8d3a138c133e39d17","qualification_evidence":false,"schema":"qoredb-labs/towline/v1","synthetic":true,"writes":3}
QOREDB_TOWLINE_DETAIL {"encoded_bytes":3054,"nonwrite_bytes":1425,"nonwrites":3,"record_count":6,"schema":"qoredb-labs/towline/detail/v1","write_bytes":1629,"writes":3}
```

The structural JSON is identical in debug and release. `checked` counts the 6 decoded
journal records whose outcomes were checked against the source; interrupted replay
made 9 outcome comparisons including 3 idempotent restart rechecks. SHA-256 of the
compact JSON after the `QOREDB_TOWLINE ` prefix with no trailing newline is
`77cbeea6343673864865bad115868c3637e1f8a2c8f545688d75f6136f616d5d`; the test asserts
this post-prefix digest and both profile runs were checked to match.

## Refusal controls

All refusals left the destination absent and removed any staging directory,
including failures after some records had entered staging:
wrong base package binding (before restore); missing/pruned final nonwrite read from
the journal file (decodes 5 records, then terminal binding refuses before restore);
damaged journal byte stream and missing final newline (decoder refuses before replay);
reordered records with original digest (binding refuses before restore); reordered
records with rehashed inventory digest (replay outcome mismatch, staging removed);
foreign-store record with rehashed inventory digest (base identity refuses before
restore); altered request with **stale recorded intent** and rehashed inventory
digest (intent check refuses before restore); altered same-length request with
**recomputed intent** and rehashed inventory digest (intent passes; independently
retained feed digest refuses after staging replay, before activation); incorrect
outcome with rehashed inventory digest (replay outcome mismatch, staging removed).
Omissions are refused from the separately held count/digest, not discovered from the
restored store.

## Evidence

Tests: 4 passed, 0 failed in debug and release; strict clippy `-D warnings` and
targeted rustfmt check exit 0. Names:
`damaged_journal_bytes_and_pruned_last_record_refuse_before_replay`;
`event_only_recovery_matches_feed_but_loses_durable_decisions`;
`guarded_inventory_restores_exact_state_and_interrupted_replay`;
`inventory_controls_refuse_foreign_missing_reordered_tampered_and_wrong`.

The same replay commands work in Nushell and Bash:

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --test towline -- --nocapture --test-threads=1
direnv exec . cargo test --release -j 1 --locked --offline -p qoredb --test towline -- --nocapture --test-threads=1
direnv exec . cargo clippy -j 1 --locked --offline -p qoredb --test towline -- -D warnings
direnv exec . rustfmt --check --edition 2024 crates/engine/tests/towline.rs crates/engine/tests/towline/wire.rs crates/engine/tests/towline/fixture.rs crates/engine/tests/towline/replay.rs crates/engine/tests/towline/controls.rs
```

## Limits and named gaps

A complete external inventory is only a **hypothesis**, not evidence it is durably
captured before ACK. The loss window remains between the source's durable guarded
decision commit and a durable append or ACK of the external inventory record; a
crash, capture pause, or cut in that interval can lose a decision while the event
feed stays complete. This test models the inventory as a local disposable fixture
file. No producer or consumer is implemented, no pre-ACK capture is proven, and no
inventory crash or concurrent capture is exercised.

The base must be the exact recorded image. The fixture also refuses
transactions whose original client cut predates that image, even
though such requests can be legal. The whole journal and feed fit
in memory here; neither traversal is a bounded production replay.
Publication is a controlled single-process temporary-staging rename only,
not a crash-safe release activation fence. Not tested: branch, quorum, two-unit or
external-tier stores; multi-writer contention; fencing or activation authority;
retention/erasure; independent custody or authenticity (SHA-256 detects accidental
change, not provenance); capacity, storage overhead, or throughput. The extra
round trips or storage cost needed to capture nonwrites before ACK are unpriced.
