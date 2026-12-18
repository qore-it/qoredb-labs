# Physical storage policy (opt-in)

This document describes the opt-in learned compression policy in
`crates/storage-ml` and the interface it uses to influence QoreDB physical
storage. It is a policy about **whether to attempt** bounded LZ4 compression of
an already-canonical transaction frame. It is not an authority over durability,
reads, acknowledgements, integrity or retention.

This policy applies at ingest. The separate [sealed packing policy](operator.md#version-packing)
can subsequently select a smaller representation without changing
the ingest threshold or consulting a trained model. It is opt-in.

## Product contract

The product core exposes:

```rust
pub trait CompressionPolicy {
    fn try_compress(&self, plain: &[u8]) -> bool;
}

pub fn Store::commit_with_policy(
    &mut self,
    request: &CommitRequest,
    policy: &dyn CompressionPolicy,
) -> Result<Receipt>;
```

The core passes the exact canonical encoded transaction frame to the policy. It
then enforces the rest of the contract itself:

- no compression attempt when the canonical plain frame is shorter than
  `MIN_COMPRESSION_BYTES` (1024 bytes);
- accept compressed bytes only when
  `plain.len().saturating_sub(compressed.len()) >= minimum_compression_savings(plain.len())`,
  where `minimum_compression_savings(plain_bytes) = 256.max(plain_bytes / 20)`;
- decompress and verify round-trip equality before a compressed frame is stored;
- checksum the stored frame and keep read, ACK and durability semantics
  unchanged.

`qoredb` publicly re-exports `CompressionPolicy`, `RuleCompression`,
`MIN_COMPRESSION_BYTES` and `minimum_compression_savings`. The default
`RuleCompression` is deterministic: attempt if and only if the plain frame is at
least 1024 bytes.

A policy therefore cannot make the store weaker. Returning `true` only permits a
bounded attempt; returning `false`, panicking-free refusal, or an invalid model
simply selects the normal uncompressed path.

## What the learned policy is

`qoredb_storage_ml::Model` is a linear predictor of the **actual LZ4 savings
ratio** for a canonical frame.

1. The exact plain frame bytes are inspected only through bounded aggregate
   features. At most 2048 bytes are sampled, using windows spread across the
   frame. Features are:
   `log2_frame_len`, `zero_fraction`, `printable_ascii_fraction`,
   `high_byte_fraction`, `byte_entropy_norm`, `distinct_byte_fraction`,
   `adjacent_equal_fraction`, `repeated_4byte_fraction`.
2. Calibration measures real LZ4 block compression on bounded training frames
   (maximum 64 KiB per labelled frame), verifies the LZ4 round trip and records
   the measured savings ratio as the label.
3. A linear model is trained offline with Burn on the CPU
   (`burn = 0.22.1`, `default-features = false`, features `std`, `flex`,
   `autodiff`). Serving reimplements the same dot product in plain finite `f32`
   arithmetic; a test checks parity with Burn.
4. The artifact stores feature names, normalization mean/scale, weights, bias,
   the predicted-savings threshold and training metadata. It stores **no frame
   bytes, user text, identifiers, payloads or telemetry**.

At serving time the model returns `true` only when all of these hold:

- the frame is at least `qoredb::MIN_COMPRESSION_BYTES`;
- the frame is within the measured training envelope
  (`plain.len() <= training.max_frame_bytes`);
- the prediction is finite;
- the predicted savings ratio clears the artifact's `attempt_threshold`;
- predicted savings in bytes clear
  `qoredb::minimum_compression_savings(plain.len())`.

Frames larger than the measured envelope have no validated training evidence.
For those frames the policy falls back to the deterministic core rule: attempt
when the plain frame is at least 1024 bytes. It does not treat extrapolated
model output as validated. The core still makes the final decision from the real
compressed result.

## Strict, versioned, fail-closed artifacts

`qoredb_storage_ml::Model::load(path) -> Result<Model, ModelError>` reads at most
1 MiB and rejects:

- unknown JSON fields, schema, version or feature set;
- dimension mismatches and feature-name mismatches;
- non-finite weights, bias, mean, scale or threshold, and non-positive scales;
- artifacts that do not record the same minimum frame bytes, a valid measured
  maximum frame envelope, and the core savings rule as this build;
- artifacts that claim production qualification or are not marked screening
  only.

A load failure is terminal for that artifact. The CLI reports it and does not
commit. If inference itself cannot produce a finite value, `try_compress`
returns `false`; the core stores the frame through its normal path. No invalid
model can turn into permissive data handling.

Artifact version 2 example (abridged):

```json
{
  "schema": "qoredb.storage-ml.linear",
  "version": 2,
  "feature_set": "qoredb-frame-stats-v1",
  "feature_names": ["log2_frame_len", "..."],
  "num_features": 8,
  "mean": ["..."],
  "scale": ["..."],
  "weights": ["..."],
  "bias": 0.0,
  "attempt_threshold": 0.05,
  "training": {
    "label": "lz4-block-real-savings-ratio-v1",
    "qualification": "not-qualified",
    "provenance": "synthetic-screening-only",
    "screening_only": true,
    "min_frame_bytes": 1024,
    "max_frame_bytes": 9381,
    "savings_rule": "qoredb-min-compression-savings-v1",
    "samples": 140,
    "epochs": 500,
    "learning_rate": 0.15,
    "initial_loss": 0.33393,
    "final_loss": 0.00379
  }
}
```

## Calibration and held-out evaluation

The library API is:

```rust
let (model, report) = qoredb_storage_ml::calibrate(
    &train_frames,
    &heldout_frames,
    &CalibrationConfig::default(),
)?;
```

`calibrate` does not save or deploy anything. It rejects empty sets, invalid
thresholds, unbounded frames and label failures. It also rejects any held-out
frame whose exact content (SHA-256 digest and byte equality) appears in the
training set, even when the two fixture files have different paths; hashes are
not a general independence proof, only an exact-duplicate guard. It trains only
from real LZ4 measurements, refuses to return a model whose held-out predictions
are not finite, and compares against `DefaultSizeRule` on the separate held-out
set.

Training is hard-bounded: at most 100,000 rows, at most 2,000 epochs and at most
20,000,000 sample-epochs per run. The CLI validates `--epochs` against the same
cap instead of accepting unbounded values.

`CalibrationReport` records:

- training and held-out sizes, frames skipped because they are below the core
  minimum, the largest measured training frame, epochs, learning rate,
  initial/final loss;
- provenance, `screening_only = true`, and
  `qualification = "not-qualified"`;
- model and default-rule metrics: attempts, true/false positives and negatives,
  precision, recall, realized savings bytes and wasted attempts;
- a `model_beats_default` screening flag.

The included fixtures are generated synthetic transaction-shaped frames under
`crates/storage-ml/fixtures/`:

- `train_synthetic.jsonl`
- `heldout_synthetic.jsonl`

They exist to screen the learning path. They are **not** representative of the
owner's data and must not be used to claim capacity, performance or joint
qualification. This model and action space are not constraints on new
[algorithm and model proposals](domain-history.md#when-a-new-algorithm-or-model-earns-an-experiment).
Current screening result with the included fixtures at 500 epochs:

- 140 training frames, 105 held-out frames, maximum measured training frame
  9,381 bytes;
- loss decreased from `0.33393` to `0.00379`;
- model attempts `68`, default rule attempts `105`;
- both realize `322,895` savings bytes on held-out data;
- model confusion: `60` true positives, `8` false positives, `0` false
  negatives, `37` true negatives.

These are bounded synthetic-screening numbers only, not a G09 or deployment
claim. Re-run them after any backend, feature-set or fixture change.

**The calibration benefit did not transfer.** In [Domain 026](research/domain-026.md#transfer-of-the-learned-policy),
all 386 eligible rule attempts per run were worthwhile. Across three local
deployments the predictor withheld 307 useful attempts and avoided no wasted
ones, missing 167,849 B of possible savings on those generated frames.
This measures compression opportunities, not actual device writes or money.
Keep `RuleCompression` as the default. The [optimisation roadmap](roadmap.md#4-autonomous-database-optimisation)
requires evidence of a new opportunity before training another challenger.

Run the screening tests with:

```sh
cargo test -p qoredb-storage-ml
```

The explicit calibration CLI is:

```sh
cargo run -p qoredb-storage-ml --bin storage_ml_calibrate -- \
  crates/storage-ml/fixtures/train_synthetic.jsonl \
  crates/storage-ml/fixtures/heldout_synthetic.jsonl \
  /tmp/qoredb-storage-model.json \
  --synthetic-screening
```

It refuses to use the same path for train and held-out data, rejects exact
duplicate frame content across the splits, caps epochs, writes only to the
explicit output path, prints the report as JSON and states that the artifact is
not deployed. Real calibration must use separately reviewed, approved and
representative traces; synthetic results are screening only.

Fixture format is JSONL, one object per line:

```json
{"id":"req/...","frame_hex":"7b2273746f7265..."}
```

The loader bounds file size (32 MiB), frame count (100,000), decoded frame size
and hex syntax.

## Opt-in use through the product CLI

The model is loaded only when the operator asks for it. The CLI owns this flag
and this crate only supplies `Model::load`:

```sh
cargo run -p qoredb-cli --features learned-storage -- \
  ingest ROOT INPUT \
  --storage-model /path/to/model.json
```

Without `--storage-model`, ingestion uses the deterministic default rule. With
the flag, the CLI loads and validates the artifact, then passes `&model` as
`&dyn CompressionPolicy` to `Store::commit_with_policy`. A missing or invalid
artifact is an operator-visible error; it is not silently ignored and does not
alter previously stored data.

There is no implicit deployment, auto-loading, runtime training or model
download. Training is an offline calibration action, not part of ingest.

## Safety and limitations

- The model never stores or emits raw payload text. It derives only aggregate
  byte statistics from a bounded sample of the canonical frame; the artifact
  contains only linear parameters and metadata.
- The policy does not read, acknowledge, retain or delete data. Core checks
  round-trip losslessness and checksums.
- Labels are real LZ4 measurements; no expert or synthetic quality labels are
  invented. The synthetic fixtures are only an offline screening data source.
- Calibration labels are bounded to frames of at most 64 KiB and one training
  run accepts at most 100,000 bounded rows. The core may store larger canonical
  frames (up to its configured frame limit); features remain bounded, but this
  artifact has no measured evidence for those sizes. For a plain frame larger
  than the artifact's `max_frame_bytes`, the policy deliberately falls back to
  the deterministic 1024-byte rule instead of extrapolating. A production
  calibration should cover the approved size distribution.
- Changing `MIN_COMPRESSION_BYTES` or the core savings rule invalidates an old
  artifact by design. Retrain and re-review rather than relaxing validation.
- Held-out comparison is evidence about one bounded offline experiment. It is
  not a representative-trace result, not a durability or capacity result, not a
  multi-PB measurement, not a G09 claim and not production qualification.

## Verification

- `cargo test -p qoredb-storage-ml` runs bounded feature, label, training,
  artifact-validation and real `Store::commit_with_policy` tests.
- The tests prove loss decreases during Burn training, serving arithmetic
  matches Burn, artifacts round-trip and reject tampering, model policy decisions
  are used by the real store, and held-out realized savings are preserved while
  attempts are reduced against the default rule.
- Full workspace compilation and broader product verification remain with the
  parent integration owner.
