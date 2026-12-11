# Smaller durable decision records

**Decision:** how much redo can we remove without changing what the
checkpoint writer can recover? The [write-pressure contrast](checkpoint-write-pressure.md)
missed the 64 KiB per ACK journal gate by about 10.5 KB per decision.
It also missed the latency gate; fewer bytes might not fix the queue.

## Frozen selection

- Use one untimed release run with the same 1,024 cold transactions,
  130 offers and rotation every four ACKs. Inspect every actual raw delta
  just after publication, before pruning. Count bytes overwritten or
  discarded within the decision and size three records including their
  framing: original, coalesced final writes, and lossless compression of
  the exact original record.
- Coalescing must preserve original bytes that were never overwritten,
  final length, and zeroing after truncate and re-extension. Require
  equality against raw replay on arbitrary base images, including
  truncation and writes crossing page boundaries. Prefer coalescing if
  it meets 64 KiB mean per ACK. Otherwise prefer an existing lossless
  codec if its complete encoded records meet the gate; that tests a
  smaller record without changing catalog replay semantics. Only
  consider a new logical decision format if neither fits.
- For compression, retain the raw delta digest for journal chaining and
  independently verify the outer encoded frame. Check both encoded
  length and declared decoded length against the existing 1 MiB bound
  before allocating a decoded record. Keep the eight-record cap from the
  older checkpoint. A malformed or damaged record must fail closed.

## Matched comparison

Use the chosen record in the existing
[write-pressure protocol](checkpoint-write-pressure.md#frozen-test). Keep
the reference writer, offer schedule, rotation rule, per-arm durability,
recovery oracle and all budgets unchanged. Do not add an encoding-size
assay to the timed path. Prove retry receipts and packed locators after
newest-checkpoint loss, including a chain with both raw and compact
records. Keep normal writer settings unchanged.

Stop after one measured choice and its matched test. If the byte screen
passes but latency still fails, the next test separates the durable
publication waits; it must not tune rotation or weaken ACKs to make the
number look better.

```sh
ulimit -c 0
QOREDB_CHECKPOINT_REDO_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::write_study::assay::measure_redundant_redo \
  -- --exact --nocapture
```

## Untimed selection

All 130 raw deltas were read back after ACK. Re-encoding the decoded raw
changes reproduced the exact original records. The lossless envelopes
decoded to the original changes and retained the same anchors.

| Representation | Total bytes | Mean bytes per ACK |
|---|---:|---:|
| Original | 9,885,207 | 76,040 |
| Coalesced | 9,813,460 | 75,488 |
| Lossless | 1,863,373 | 14,334 |

Coalescing discarded 62,400 overwritten or truncated write bytes across
the stream and saved about 552 encoded bytes per ACK. It did not meet
the 64 KiB gate. Lossless compression saved about 81%; test that encoding
before inventing new logical redo semantics.

The experiment opts in via `CheckpointStore::set_journal_encoding`.
Create and reopen still default to raw for new decisions; recovery can
read a mixed chain. Both the stored bytes and the decoded record remain
under the same 1 MiB per-record bound.

```sh
QOREDB_CHECKPOINT_WRITE_FULL=1 QOREDB_CHECKPOINT_WRITE_ENCODING=lossless \
  cargo test --release -p qoredb --locked --offline --lib \
  two_unit::checkpoint::write_study::checkpoint_write_pressure \
  -- --exact --nocapture --test-threads=1
```

## Timed result

The byte screen passed in all three pairs: **14,334 bytes per ACK**, about
81% below the original writer's observed 76,040. The rotation screen
also passed. All 780 receipts survived the writer aborts; after losing
their newest checkpoint, each candidate replayed six records from the
older generation. A separate mixed raw/compressed chain preserved packed
placement and refused a damaged encoded record. All four lossless
publication-abort cases passed.

| Pair | Reference ACK p99 | Lossless ACK p99 | Lossless rotation p95 | Offers due in rotations |
|---|---:|---:|---:|---:|
| 1 | 16.3 ms | 1,072.9 ms | 12.2 ms | 28 |
| 2 | 19.2 ms | 1,080.5 ms | 13.1 ms | 20 |
| 3 | 19.1 ms | 1,105.0 ms | 13.3 ms | 21 |

All three reference arms qualified, and all three lossless arms missed
the latency gate. Candidate commit service took 1.736–1.762 seconds
against a 1.032-second arrival window, before counting 0.374–0.383 seconds
of checkpoint work. Smaller records solved the byte miss, not the queue.
The earlier raw run was not a contemporaneous raw-versus-lossless latency
comparison, so these results do not estimate compression's effect on p99.

**Decision: isolate the durable publication waits.** Time payload staging,
encoding, journal persistence and root publication separately under the
same pacing and ACK contract. Keep lossless encoding opt-in; do not tune
rotation, weaken durability or move to a larger fixture yet. The
[phase test](durable-phase-attribution.md#observed-result) has since
selected bounded group publication as the next proof.
