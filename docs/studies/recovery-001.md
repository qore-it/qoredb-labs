# R01 — when does this store pay for recovery?

## Decision

The then-current 10 TB baseline required useful durable ingest and a limit on time
to become writable after an unclean stop. The initial screen measured clean
reopens only. Compare `Scan` and `AllocatorSnapshot` on the same engine and
failure profile before selecting either for the owner's corpus.

`redb` 4.4.0 records allocator state on an ordinary clean close, even in `Scan`
mode. A process killed after that store is opened, but before a new commit,
may have a valid allocator snapshot. Classifying by recovery mode or process
status alone would give the wrong answer. The QoreDB observation records the
backend's full-repair progress callbacks separately from elapsed time and
the schema check. It does not infer device reads, verified pages or power-loss
durability from a callback count.

## Predeclared comparison

- Both arms use immediate two-phase commits, the same deterministic fixture
  geometry and durable cut, fresh disposable stores, default rule compression,
  and the same configured cache. Use multiple sizes with the same write shape
  and ordered input for each pair. Do not reuse the owner's data or fit a new
  storage policy.
- Measure a clean shutdown control for each mode and an actual killed writer
  with a completed durable commit and **no clean close since it**. The control
  checks are zero full-repair callbacks on clean open, callbacks after a killed
  `Scan` writer with a fresh commit, and no full-repair callbacks on the matched
  `AllocatorSnapshot` path. Report differing or unexplained paths as such.
- Count useful committed work, time the backend open and QoreDB schema check
  separately, compare encoded/file/allocated bytes, and separate verification
  from time to become writable. Use bounded readback of all committed frames
  against an independent expected workload and check retry identity and later
  writable operation. A retry is not credited as new useful work.
- The local study uses normal Linux process failure, one host and uncontrolled
  filesystem/device cache. Retain successful and rejected observations. Choose
  the study's explicit byte caps and paired sizes before invoking the runner.
  Do not extrapolate to 10 TB, crash during a device flush, or multi-host operation.

Reject a mode for the specified workload if it changes an answer, loses durable
work, or puts work beyond a declared limit. Without the owner's limits or a
representative run, a difference can explain the mechanism and justify the
next measurement; it cannot select the production mode. If even the repaired
path and the snapshot write path cannot jointly meet the declared envelope,
compare sealed segments and a bounded active tail without weakening durability.

## Local matrix

Use one event and 64 KiB of payload per transaction, a fixed 16-entity key set,
and the same input seed on both modes. Run 1, 8 and 64 MiB histories with 16,
128 and 1,024 commits respectively, so history grows without increasing the
payload on each commit. Each of the two repeats includes both modes at each
handoff: clean close, kill after the last durable commit, and a kill while
staging after a clean reopen. That last case deliberately does not advance the
committed cut after the clean close.

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb-recovery-study
lab=$(mktemp -d /tmp/opencode/qoredb-recovery.XXXXXX)
for cell in 1:16 8:128 64:1024; do
  size=${cell%:*}
  batches=${cell#*:}
  target/release/qoredb-recovery-study \
    --sizes "$size" --batches "$batches" --entities 16 --repeats 2 \
    --handshake-timeout-ms 90000 --base "$lab" --cleanup > "$lab/$size.json"
done
```

## Research replay control

Use only admitted recovery cells as answer references for one research-loop
exercise. The outcome is binary: did the pinned backend enter its full-repair
callback path? Hold out a larger history profile from seeding. The two rules
are fixed before looking at the results: a mode-only rule predicts a scan for
every `Scan` open; a boundary-aware rule predicts a scan only for `Scan` after
an unclean stop with a fresh durable commit. Neither rule sees the callback
counts when producing its answers. Input identities exclude the expected
answer; the verifier computes labels by exact equality against measured cases.
Use the same declared replay accounting for both rules. This is a test of the
feedback path and a discriminating negative control, not a model-training run,
evidence of general research-agent improvement, or pricing evidence.

The reproducible driver projects candidate-visible fields before generating
answers. It rejects a non-passing report or an existing replay directory:

```sh
cargo build --release --locked -p qoredb-goals
nu tools/replay-recovery.nu "$lab" target/release/qoredb-goals
```

It leaves the case sheets, private references, answers, verifier evidence, and
research archive under `$lab/replay`. The smaller history seeds the incumbent;
the two larger profiles are replayed on a fresh holdout. The synthetic declared
replay cost is identical per case in both arms and is not a measured system cost.

## Serving guard

The foreground open now refuses before this backend starts a full repair.
`qoredb recover ROOT` explicitly permits that work and prints the observation;
it is not an end-to-end audit. A valid allocator snapshot may still be loaded
on the foreground path. Neither path has a declared upper runtime bound at
10 TB. The operator's separate `audit` stays an explicit, bounded page walk.

## Observed result — 2026-12-11

All **36 variants** passed mode, handoff, callback-path and streamed-oracle checks
on one Linux/XFS host. Each oracle checked the full committed feed and input
digest, audit totals, exact retry and a new post-recovery commit. All disposable
case roots were removed by their owning runner. The OS and device caches were
uncontrolled.

| Logical history | Killed `Scan`: open + schema | Killed `AllocatorSnapshot`: open + schema |
|---|---:|---:|
| 1 MiB | 4.195–4.450 ms | 2.044–2.178 ms |
| 8 MiB | 8.333–12.694 ms | 1.424–2.190 ms |
| 64 MiB | 34.285–35.752 ms | 2.238–2.278 ms |

Ranges show both repetitions, not confidence intervals. Every killed `Scan`
writer produced three full-repair callbacks after a fresh durable commit.
Killed snapshot writers, clean closes in either mode, and the staging-only
control after a clean reopen produced zero.

The faster reopen was not free. At 64 MiB, the sum of 1,024 commit latencies
was **4.254 and 4.376 s** in `Scan` versus **4.392 and 4.505 s** with snapshots
(about 3% higher in each matched pair). Child process `write_bytes` was
199,675,904 versus 220,766,208 in both pairs, about **10.6% higher**. These are
Linux process counters, not device write amplification. The authority file
occupied about 128.4 MiB of allocated space in both arms for this 64 KiB
event shape. That is a reason to inspect record placement at other event sizes,
not a general 2× space estimate.

**Construction decision:** keep `AllocatorSnapshot` as the leading candidate
for short crash recovery in the next representative run; do not change the
production selection or make a 10 TB claim. Keep the explicit full-repair guard.
The remaining discriminator is whether snapshot maintenance meets the owner's
ingest and resource limits as retained history grows. If it does not, compare
bounded active tails over sealed segments under the same durable-ACK contract.

### Source and research checks

- The read-only preflight hashed all 595 bytes of `examples/events.ndjson`
  and found four candidate transactions, five events and 26 logical payload
  bytes. Import and audit agreed on those counts. Replaying the file returned
  four replays and no new commits. A 594-byte cap refused before reading.
- `verify-replay` turned the observed callback results into exact labels.
  On 24 larger-profile holdout cases, mode-only scoring was **16/24** and
  boundary-aware scoring was **24/24**. The research archive promoted the
  boundary-aware rule. The study admission controls already require the
  expected recovery paths, so this is an exercised research feedback path,
  not independent confirmation of model improvement or causal cost savings.
  The default product gate separately refused the promoted research evidence
  on both the capacity floor and the synthetic source kind.
- `cargo fmt --all -- --check` and workspace all-target, all-feature Clippy
  with `-D warnings` passed. Debug workspace tests passed **170 tests**; release
  engine/operator tests passed **98**. Each also passed six engine process-abort
  cases and the separate CLI repair-admission harness.

### Evidence identity

- Compiled workspace and study-driver source manifest:
  `ad88aa56ee56ace84526f252991c4d85e4910d4495113f0266989c20fd5b5c89`.
- Release study binary:
  `ab4fcf6c4d3bee62f55cbded2698648c156f5a2f86959b289df3e9d73bba22d1`.
- Ordered 1/8/64 MiB report SHA-256s:
  `6cc66e2f2365aeb21b1facc9eb7d0e1fb321ddd6ec8361147ca6096139e70a65`,
  `4e95a898468c2efc1c71b9fe1102168419eeb69da6b9ac7ba949a8b349a6145c`,
  `2674c983e367d9618f8788d1b003854110e0414102848d11609035a68a8ca161`.
- Research round SHA-256:
  `68f92c2f417b2bc44625aa415f9b4306167517b4a7afc761dfb5c1418b4eef5d`.
- Local run directories (not durable retention): `/tmp/opencode/qoredb-r01.C3EkTc/`,
  `/tmp/opencode/qoredb-r01-source.1oncD9/`, `/tmp/opencode/qoredb-r01-gates.d7UhsA/`.
