# Lifeline: withholding a reply on an unverified base and its suffix

**Keep the refusal rule, reject waiting for a full backup on the reply path.**
In one tiny generated ordinary main store, three post-cut decisions and a
pending delivery acknowledgement were captured while Stillwater staged the
base. Refusing a protected reply while that base was not yet verified was an
explicit `UnprotectedBase` stop, not an abort. After the base package was
verified and the suffix tip was checked, the four replies were released.
Deleting the source and recovering from only the base package and suffix
reconciled every exposed result, including exact retries and the feed. The
eager-reply control lost the effect of a reply that claimed success.

Protocol: [lifeline-protocol.md](lifeline-protocol.md), SHA-256
`260d7d3d20147fd3fbdc35501e37b7b91b2f3207b38c3b38e5df891d731aca62`.
Synthetic single-owner, serial main-only test under the existing Stillwater
copier. Not qualification evidence, promotion, deployment authorization, a
production format or a service command. No P001 or public API change.

Sources: [Lifeline root](../../crates/engine/src/backup/stillwater/lifeline.rs),
[suffix codec and binding](../../crates/engine/src/backup/stillwater/lifeline/wire.rs),
[writer gate and file sink](../../crates/engine/src/backup/stillwater/lifeline/owner.rs),
[private staged replay](../../crates/engine/src/backup/stillwater/lifeline/replay.rs),
[loss interleavings](../../crates/engine/src/backup/stillwater/lifeline/loss.rs),
[refusal controls](../../crates/engine/src/backup/stillwater/lifeline/controls.rs).

## Live image, gated replies and staged replay

The seeded store had base head `2`, `3` events, an older client pin at head `1`
and one pending delivery through `2`. Inside `Snapshot::package`'s
`after_frames` callback, while staging was in progress and no base package
existed, the serialized owner used old pins for:

1. a stale conflict at the pre-snapshot head `1`;
2. a guarded two-event write at the snapshot cut, reaching head `3`;
3. a read-only decision at head `3`;
4. acknowledgement of the existing pending delivery token.

Each decision or acknowledgement was written to `suffix.records` and synced
before any reply was considered; its reply was deferred because the base was
not protected. Attempting a protected reply in that state returned the explicit
`UnprotectedBase` stop and blocked the reply (`blocked_replies: 4`). The
Stillwater package operation then produced the base image, which was verified
against its report. A separate tip was written atomically with file and
directory syncs, binding the base cut/info/package SHA-256/physical bytes to
the retained record count, encoded bytes, inventory SHA-256, terminal
`StoreInfo`, feed SHA-256 and consumer checkpoint. Reloading the tip from disk
checked it before the four deferred replies were released.

The four suffix records were **1 write, 2 nonwrites and 1 ACK** at a terminal
head `3` / `5` events; the base stayed at head `2` / `3` events. The main run
counted **8 suffix syncs** (parent after directory creation, directory
after record-file creation, four record syncs, tip and directory) and **1 tip
check**. The source was dropped, reopened to confirm its terminal state, then
deleted before recovery. Recovery read only the verified base package and the
suffix files, restored into private staging, and after a controlled replay
drop/reopen following record 2 replayed from the beginning idempotently:
**6 checked records, 6 replay actions, 2 idempotent rechecks and 4 terminal
retry checks**. Outcome lookups, exact retries, full feed digest, terminal
counters and consumer acknowledged checkpoint `2` matched after recovery and
after another reopen. Only that consumer checkpoint durability is checked;
downstream delivery effects are not modelled or claimed.

## Loss interleavings and the eager control

Controlled stops used real file writes, syncs, an invalid append target and drop/reopen
under one owner; they are not process death or power-loss tests. Source paths
were deleted before recovery in every case.

| Stop | Result | Recovery |
|---|---|---|
| Before commit | `BeforeCommit`, no local effect or record | Base+suffix base state |
| After local commit before tail | `PostLocalPreTail`, local commit present, no record/tip/reply | Missing decision absent; retry commits fresh, not an invented abort |
| After record before tip | `TailRecordedBeforeTip`, reply held | Refuses `LostTip`; no destination exposed |
| After protected publication before reply | Reply not exposed; record and tip durable | Reconciles the decision; exact retry returns same outcome with no duplicate event |
| After reply | Reply exposed; record and tip durable | Reconciles the exposed decision and exact retry |
| Capture failure | A directory in place of the suffix file rejects append; `CaptureFailed`, no reply | The owner refuses subsequent work. After removing the injection, the previous empty suffix recovers; no exposed result lost |

The **eager-reply control** committed a write and exposed its successful reply
before any suffix record was captured, then lost the source. Recovery from the
valid base and empty suffix lacked that outcome and feed event: the old
control lost an acknowledged effect (`eager_missing_effect: 1`).

## Refusal criteria and limit

Seventeen refusal controls checked independent binding and validation: wrong
base binding, wrong tip base, missing base package (suffix alone cannot protect
the first base), damaged bytes without final newline, missing final record,
gap, reordered records, stale intent, changed request without and with a
rehashed tip (inventory and feed-digest refusals), incorrect outcome, foreign
store record, altered ACK checkpoint, tip/ACK checkpoint mismatch, wrong token,
lost tip at an equal business head, and a record tail beyond the retained tip.
All left the destination absent and removed staging.

Eight suffix entries were accepted; the ninth decision was refused with
`Capacity` before any source commit, leaving eight validated entries and no
outcome for the refused request (`capacity_limit: 8`, `capacity_refusals: 1`).

## Marker and replay

The successful test emits one `QOREDB_LIFELINE` line. Hash the exact
compact JSON following the space, without a trailing newline.
`QOREDB_LIFELINE_DETAIL` separates variable store-dependent values: observed
`terminal_encoded_bytes` was `1940` and base package physical bytes `557056`
in both profiles, while base/inventory/feed/tip digests differ with generated
store identity and are not in the pin. No raw delivery token is printed.

From Labs in its cached environment, the same commands work in Nushell and
Bash:

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --lib backup::stillwater::lifeline -- --test-threads=1 --nocapture
direnv exec . cargo test --release -j 1 --locked --offline -p qoredb --lib backup::stillwater::lifeline -- --test-threads=1 --nocapture
direnv exec . rustfmt --check --edition 2024 crates/engine/src/backup/stillwater/lifeline.rs crates/engine/src/backup/stillwater/lifeline/*.rs
```

| Artifact | SHA-256 |
|---|---|
| [Protocol](lifeline-protocol.md) | `260d7d3d20147fd3fbdc35501e37b7b91b2f3207b38c3b38e5df891d731aca62` |
| QOREDB_LIFELINE | `5ab6c7226d3fc9dea2e5108a55de5529bca4d972cc3b0490ef99a9b7545a93f6` |

## Production limits

This is a tiny same-host, test-only fixture using disposable files. A same-disk
suffix is not protection against device failure, and controlled stops are not
process-death or power-loss evidence. There is no independent custody,
authenticity, service interface, activation fence, fencing against another
writer, retention/erasure policy, capacity bound or throughput claim. The
suffix is bounded to eight in-memory records and replayed exhaustively; the
base image must be verified and the checked tip durable before any protected
reply. Consumer checkpoint durability is separate from application effects,
and no field or latency inference is made.

The test rereads the entire feed to construct a terminal digest.
That work grows with history. The caller also waits for verification
of the first base; the ninth entry cannot proceed without renewal.
Neither is an acceptable steady-state dependency for a large live
service. This assumes a trustworthy latest tip: jointly replacing
both tip and records with an older valid pair is not detected. An
independently retained monotone witness and already protected base
are needed before a recovery claim can cover that loss.
