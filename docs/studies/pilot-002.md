# P02 — import continuity, mixed service and retrieval

This pilot follows [R01](recovery-001.md). It has three independent admission
checks. None admit a 10 TB claim: the actual data location, format, read permission,
storage placement and production limits are not supplied. All trials use
disposable local fixtures.

## Import continuity

Freeze an ordered manifest of byte lengths and SHA-256 digests. Start a cursor
bound to that manifest and one exact store. Verify an active chunk before
admitting its first write. Advance on acknowledged work; reject manifest or
target drift. Exercise an acknowledgement/checkpoint interruption and replay
without double-committing. Prove a completed chunk isn't opened again and that
the final feed agrees with an ordinary import at the matched logical cut.

## Mixed service

Pair recovery modes under the same offered schedule, commit strength, input
geometry, and query set. Include real writes, temporal point reads, bounded ranges,
durable-feed catch-up, and a controlled audit/scrub lane. Compare that lane on and
off with identical foreground work. Record queueing and completion separately
from execution time, sustainable useful work, unserved work, consumer lag, and
the audit debt at the finish. Do not credit a win that stops serving, hides
verification or changes an answer.

This is a synthetic single-owner service experiment, not a concurrent client
SLO, compaction benchmark or production placement result. Keep the largest
ordinary house fixtures within the local scratch budget. A meaningful result
orders the next representative workload; it does not replace it.

The release matrix uses 8 and 64 MiB of seed payload with 256 and 2,048 seed
commits respectively: 32 KiB per seed commit in both profiles. Use 32 entities,
512-byte measured writes, an 8 MiB configured cache, 192 paced cycles at a
1,600 µs virtual offer interval, and 24 burst cycles at 50 µs. Rotate the
four cells over four repeats per profile. Retain per-operation evidence; no
fixture's store is needed after the oracle passes. The study has local safety
caps, not owner-approved latency or throughput thresholds:

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb-mixed-study
lab=$(mktemp -d /tmp/opencode/qoredb-p02-mixed.XXXXXX)
for cell in 8:256 64:2048; do
  size=${cell%:*}
  batches=${cell#*:}
  target/release/qoredb-mixed-study \
    --initial-mib "$size" --initial-batches "$batches" --entities 32 \
    --write-bytes 512 --cache-bytes 8388608 \
    --paced-cycles 192 --paced-interval-us 1600 \
    --burst-cycles 24 --burst-interval-us 50 --repeats 4 \
    --max-wall-ms 45000 --max-write-bytes 1048576 \
    --max-evidence-bytes 2097152 --base "$lab" > "$lab/mixed-$size.json"
done
```

## Retrieval

Compare a relevance-only selection against relevance plus utility from checked
**training** outcomes. Freeze the memory pool, selectors, operator answers and
candidate-visible packet budget before dispatch. Exercise QoreDB and an unrelated
domain with fresh exact-answer inputs. Use the same responder configuration and
one selected note per case; only note selection should vary. Keep exact answers
and score calculation with the operator. Report absolute successes per domain
and paired improvements/regressions, not just aggregated scores.

Do not auto-adopt a selector based on a small pilot, promote fixture data through
the product gate, or claim measured inference cost or practical isolation if
the runner does not expose it. A tie or regression is useful evidence against
training or rolling out the selector on this pilot.

The model check is one fresh responder session per arm. Both use the same
agent configuration, have the same visible packet budget and are instructed
to answer without tools. Inspect the operator-accessible session metadata
after completion for provider/model/variant, tool steps, token usage and
reported cost. Do not export prompts or reasoning in the receipt. Packet
separation is procedural; do not call it process isolation. A changed model,
an extra tool step, access to the reference, or an incomplete case set makes
the comparison inadmissible. Keep that result; do not rerun the same holdout
as though it were fresh.

`tools/model-pilot-receipt.nu` is the operator check for this runner. From a
named completed child session it preserves the exact answer JSON separately
from redacted model and usage metadata. It refuses multiple assistant messages
or any content block other than text or reasoning; reasoning blocks are
never exported. Calibrate it on a disposable answer before using a holdout.
Reported usage is provider telemetry, not a bill reconciliation.

## Observed results — 2026-12-11

### Import

An ordered, producer-hashed three-chunk fixture stopped after three
acknowledged transactions. A second `--start` refused rather than replacing
its cursor. A divergent restore with the same store ID, head and event count
also refused: the acknowledged receipt differed. A byte change in the active
chunk of the same length caused zero new commits and left the cursor unchanged.

After removing the already completed chunk and restoring the exact active
chunk bytes, resume verified only the two unfinished chunks and committed the
remaining two transactions. The normalized full feed matched a single
ordinary import (five transactions, six events). Another resume verified
zero chunks and committed nothing. The regression suite also exercised real
SIGKILL after a checkpoint and successful retry without duplicates.

The 128 MiB chunk, 131,072-entry and 16 TiB raw-plan limits can represent the
10 TB scale. An explicit **metadata-only** test admitted a declared 10 TB
sequence and stopped at the missing first chunk. None of those bytes were
present or imported. See [the operator protocol](../import.md).

### Mixed-service observations

All **32 release cells** completed, met paced goals, retained uncapped
operation rows and passed the full oracle. Burst refusal was 72–78 requests
per cell, not uncounted ingest. An audit-on cell finished with at most one
transaction past its audit cursor; verification was not shifted into the
post-window audit.

Midpoints of the middle two per-cell **paced completion p99** samples, in
milliseconds of modeled queue delay plus actual service:

| Seed history | Mode | Audit off | Audit on |
|---|---|---:|---:|
| 8 MiB | Scan | 10.6 | 14.8 |
| 8 MiB | AllocatorSnapshot | 13.3 | 13.2 |
| 64 MiB | Scan | 9.8 | 36.5 |
| 64 MiB | AllocatorSnapshot | 8.2 | 42.1 |

The CLI summaries use the upper middle sample instead of this midpoint.
The per-repeat tails varied materially. These are virtual FCFS observations
with uncontrolled host caches, not network latencies or a universal mode
ranking.

**Decision:** carry both durability modes forward. At the larger local
history, serialized audit work kept up but coincided with materially worse
completion tails in several repeats. Test a separately budgeted scrub lane
with an explicit coverage/debt bound before selecting a maintenance policy.
Dropping verification or scoring only the happy-path commit rate isn't a win.
The subsequent [A03 wall-clock comparison](audit-003.md) tested that candidate.

### Retrieval

The same verified, tool-free responder configuration got **12/14** with
relevance only and **14/14** with outcome-weighted retrieval. By domain that
is QoreDB **6/8 → 8/8** and scheduling **6/6 → 6/6**. Only one gain had a
different packet; the other had identical case input. Reported cost per
correct answer was about **36% higher** for the utility arm.

**Decision:** keep relevance-only as the default. The pilot used real
independent case checks and training observations, but it did not show a
repeatable causal gain at equal inference cost. The default product gate also
refused the successful arm as synthetic, below-floor evidence. See
[the retrieval evidence](../retrieval-pilot.md#observed-holdout).

### Verification and identity

- `cargo fmt --all -- --check` and all-target, all-feature Clippy with
  `-D warnings` passed. **232** debug workspace tests and **209** release
  engine/operator/goals tests passed, each with six engine process-abort
  scenarios and the separate CLI repair-admission harness.
- Normalized imported feed SHA-256:
  `95a8e7338ffd90a81c7d6128b92d3de464fab6bb95bcb1154a2a880ac484a703`.
- Mixed release runner SHA-256:
  `a0130724a30abe319215ffaa0168351112d12742fccc392156c10be749ae612d`.
  Its source manifest SHA-256:
  `f65bb11b25b657f48dced93248dd21ce67c406ca4b8fc7d91b28c291d15b0ff9`.
  The 32 operation evidence files have a digest manifest whose SHA-256 is
  `c62241e09e3e56330263df7ef60bb787ae4420f707cacbfcfce5df5cf1950d67`.
- Local run artifacts (not a durable archive):
  `/tmp/opencode/qoredb-p02-manifest.Ct9l3n/`,
  `/tmp/opencode/qoredb-p02-mixed.kUGJHg/`,
  `/tmp/opencode/qoredb-f1.lXNwhv/`, and
  `/tmp/opencode/qoredb-p02-gates.CgPKwJ/`.

No owner's data was used and no 10 TB or production SLO was qualified. An
approved sample, import mapping, test/restore capacity and declared limits
are still required under [the current baseline profile](../baseline-multipb.md).
