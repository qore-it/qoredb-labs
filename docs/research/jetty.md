# Jetty: interrupted restore and a bounded acknowledged suffix

**The generated primary was deleted while a real child restore held only
the first 1,048,576 B of a 6,299,648 B base in an unpublished staging
partial. The child remained blocked after sending readiness, exited with
code `73` only after that deletion, and its orphan was refused as a
backup. Recovery from the surviving verified package plus two outstanding
Mooring records reconciled all eight replies.** The main control was a
generated ordinary store, not an installation or device test.

Protocol: [jetty-protocol.md](jetty-protocol.md), SHA-256
`4a5f1fb972847e9ab8370869fac16b88f3c87e118db89c8a108c676573670fe5`.
Synthetic single-owner, same-host, test-only fixture. Not qualification
evidence, promotion, deployment authorization, a production format or a
service command. No private, production or real data and no network.

Sources: [owner and child](../../crates/engine/src/backup/stillwater/mooring/jetty.rs),
[child IPC](../../crates/engine/src/backup/stillwater/mooring/jetty/child.rs),
[loss and hold controls](../../crates/engine/src/backup/stillwater/mooring/jetty/controls.rs),
[tests](../../crates/engine/src/backup/stillwater/mooring/jetty/tests.rs),
[first-buffer test hook](../../crates/engine/src/backup/io.rs).

## What was interrupted

Four generated 600,000-character base commits produced base head `4`
with `4` events. `provision` wrote and verified the ordinary offline
package (`protected/`) at 6,299,648 physical payload bytes (manifest
347–352 B) before service. One writable source authority then issued
the Mooring ordinary `issue` schedule for eight records at `last=8`:
three committed writes (2 events each), one read-only decision, one
old-cut conflict, two consumer offers and one acknowledgement. All
eight protected replies were archived; Gate initialization `3` syncs
and four file/directory syncs per record were charged.

The first six records were folded atomically into the private redb
overlay, leaving cursor `n=6`, two outstanding records (`row-7`,
`row-8`; 9,547–9,705 encoded bytes) and the synced latest witness at
`n=8`, bound to the base package SHA-256. The ninth admission was
refused with `Error::Limit` before source mutation; terminal head
stayed `7` with `10` events and no `mooring/9` outcome. The terminal
consumer acknowledged `6`, left pending delivery through `7`, and the
last pending poll stayed unresolved for redelivery. A separate oracle
file in the private test root records the independently retained
expected latest selection. It is passed to `Overlay::recover` as that
retained selection check, not as an extra journal payload or record.

The child was a real process (`current_exe` ignored helper). Before
binding its private socket it verified a dedicated 0700 TempDir owned
by its effective UID, the marker file, an existing package and absent
`incoming/`. Parent and child each bound one `UnixDatagram` socket path
inside that TempDir with 10 s read timeouts. It called ordinary
`backup::restore` directly on the protected package. The
`#[cfg(test)]` thread-local hook in `backup/io.rs` fired once after the
first complete 1 MiB sink write, then the child sent `ready` and
blocked with a bounded read timeout waiting for the parent signal.

The parent received readiness and made point-in-time checks with no
sleep or progress polling: child still alive (`try_wait`), destination
absent, exactly one `.incoming.qoredb-restore-*` stage containing only
`store.qdb.partial` at 1,048,576 B (< 6,299,648 B), and durable witness,
oracle and surviving `row-7`/`row-8` unchanged. It then deleted only the
generated primary `source/`, confirmed the child was still alive, sent
the `exit` signal and waited for status `73`. The marker field
`primary_deleted_before_child_exit:true` records that ordering. Any
error before release kills and reaps the child; sockets and staging live
only under the owned private TempDir. After exit the parent rechecked the
same stage, partial digest, absent destination and child status before
recovery.

## Refusals, loss and recovery

The orphan stage was refused by `verify` and by `restore` into a fresh
destination (`2` refusals, destination absent). It was never used as
recovery input or as a Store. The surviving `protected/` package was
verified after the primary loss and equalled the original report.

Recovery read the surviving witness and replayed `row-7` then `row-8`
against the checked base binding using the independently retained oracle
selection, folded the two records (34 materialized row keys), restored a
fresh complete base copy into a new `recovered/` directory (retry of the
transfer) and materialized the overlay there. The recovered store matched
terminal `StoreInfo`, reconciled all eight replies including exact retries
of five decisions, the old-cut conflict, both offers and the
acknowledgement, matched the feed through head `7`/`10` events, and
returned the pending delivery with the original token. Consumer
acknowledgement stayed `6` with pending through `7`; the final poll was
redelivered identically. The orphan partial digest and absence of
`incoming/` were unchanged after recovery. No failed stage was activated
and only one Store writer was open at a time.

Separate hold controls in a private generated subroot showed:

| Control | Refusals | Evidence |
|---|---:|---|
| Missing manifest and truncated base payload | 2 | `verify`/`restore` failed; `control-out/` and staging absent |
| Missing then truncated required tail `row-2` | 2 | `Overlay::recover` failed both times |
| Missing, damaged or stale (`n=1`) latest witness | 3 | `Overlay::recover` failed against retained `n=2` |
| Overlay cursor unchanged after refusals | true | reopened cursor still at initial `n=0`, 0 rows |
| Failed stages activated | 0 | no destination or staging left active |
| Original protected bytes restored | true | package verified against the original report afterward |

## Observed costs and gaps

| Observation | Result |
|---|---:|
| Orphan partial written before child exit | 1,048,576 B |
| Retained base payload / manifest | 6,299,648 B / 347–352 B |
| Fresh recovery copy | 6,299,648 B |
| Total transfer attempt bytes (orphan + retry) | 7,348,224 B |
| Encoded archive records (8, largest) | 34,074–34,630 B (6,618–6,717 B) |
| Surviving archive records at loss | 9,547–9,705 B |
| Witness writes | 1,240 B |
| Overlay at loss / after recovery | 221,184 B / 200,704 B |
| Replayed records / materialized rows | 2 / 34 |
| Explicit harness fsync calls | 41 (Gate 35, overlay init 1, oracle file 1, oracle parent dir 1, fresh restore 3; child 0) |

The 41 fsyncs are the deterministic explicit calls on these paths:
Gate initialization `3` plus `4 × 8` record publications, `Overlay::new`
root sync `1`, oracle file `1`, its parent directory `1`, full restore
`3`, and the child `0` because it exited after the partial write and IPC
before any sync. Redb internal commit syncs in overlay initialization,
replayed folds and materialization, and bootstrap package write/verify
syncs, were not instrumented and are excluded from that count. Journal,
manifest and digest values vary with generated store identity and are
recorded only in `QOREDB_JETTY_DETAIL`, not in the structural pin. These
are same-host files and page-cache observations, not device or
power-loss claims; the partial write was not synced. No timing claim is
made.

## Marker and replay

The successful test emits one compact `QOREDB_JETTY` line per profile;
both debug and release match. Hash the exact compact JSON following
`QOREDB_JETTY ` without the trailing newline. The line includes the
ordering proof `primary_deleted_before_child_exit:true`. Variable sizes
and store-dependent digests are in the separate `QOREDB_JETTY_DETAIL`
line. Run from Labs with the same commands in Nushell and Bash.

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --lib backup::stillwater::mooring::jetty -- --test-threads=1 --nocapture
direnv exec . cargo test --release -j 1 --locked --offline -p qoredb --lib backup::stillwater::mooring::jetty -- --test-threads=1 --nocapture
direnv exec . rustfmt --check --edition 2024 --config skip_children=true crates/engine/src/backup/stillwater/mooring/jetty.rs crates/engine/src/backup/stillwater/mooring/jetty/child.rs crates/engine/src/backup/stillwater/mooring/jetty/controls.rs crates/engine/src/backup/stillwater/mooring/jetty/tests.rs crates/engine/src/backup/io.rs
```

| Artifact | SHA-256 |
|---|---|
| [Protocol](jetty-protocol.md) | `4a5f1fb972847e9ab8370869fac16b88f3c87e118db89c8a108c676573670fe5` |
| QOREDB_JETTY, both profiles | `407d904626628c58e9fdd5f8643e8049dbad0dc7590ca6b5402d0021d37631b4` |

## Limits

This fixture uses an ordinary generated store and a real child process,
but only same-host files, one bounded eight-record suffix, one retained
tip oracle and at most two outstanding records at loss. It does not prove
independent media, process-kill vs power-loss equivalence, authenticity,
fencing against another writer, durable reclamation or 1–10 TB behavior.
The cfg(test) hook and child helper are not reachable from non-test code;
the hook reads no environment path and the child acts only inside its
verified private TempDir. No operator use of test-only code is allowed.
