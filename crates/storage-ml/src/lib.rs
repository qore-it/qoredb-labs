//! Bounded physical storage policy for QoreDB.
//!
//! This crate learns an offline CPU policy that answers one narrow question:
//! should the product core attempt its bounded LZ4 compression of a canonical
//! transaction frame? The policy does **not** own any storage behaviour. The
//! core still enforces input bounds, losslessness, the actual savings floor,
//! read/ACK semantics and durability.
//!
//! # Learning is real and bounded
//!
//! Calibration measures actual LZ4 block compression on bounded frames, extracts
//! at most [`MAX_SAMPLE_BYTES`] aggregate feature bytes from the exact canonical
//! frame, and trains a linear savings-ratio predictor with Burn on the CPU. The
//! artifact contains only feature names, normalization statistics and weights.
//! It never stores frame bytes, user text, identifiers or telemetry.
//!
//! # Strict, fail-closed artifacts
//!
//! [`Model::load`] rejects unknown schemas, versions, feature sets and fields,
//! dimension mismatches and every non-finite parameter. A refused artifact is
//! never used to change data handling. [`Model`] implements
//! [`qoredb::CompressionPolicy`]; if inference cannot produce a finite value it
//! returns `false` and the core simply performs its normal uncompressed path.
//!
//! # Explicit opt-in only
//!
//! Calibration is a library/CLI action, not an implicit deployment. The product
//! CLI chooses to load a model through the interface documented in
//! `docs/storage-policy.md`:
//!
//! ```text
//! qoredb ingest ROOT INPUT --storage-model MODEL
//! ```
//!
//! That flag is owned by the CLI crate. This crate only provides
//! [`Model::load`], which yields a policy value for
//! `Store::commit_with_policy`.
//!
//! # No qualification claim
//!
//! Synthetic fixtures are screening only. Held-out comparison is evidence about
//! a bounded offline experiment, not representative-trace evidence, not a G09
//! result, and not permission to deploy against real data.

#![forbid(unsafe_code)]

mod artifact;

pub mod calibrate;
pub mod error;
pub mod eval;
pub mod features;
pub mod fixtures;
pub mod label;
pub mod model;
pub mod train;

pub use calibrate::{CalibrationConfig, CalibrationReport, calibrate};
pub use error::{CalibrationError, FixtureError, MeasurementError, ModelError, TrainError};
pub use eval::{
    PolicyMetrics, RuleComparison, compare_with_default, evaluate_policy, measure_frame,
};
pub use features::{FEATURE_COUNT, FEATURE_NAMES, FeatureVector, MAX_SAMPLE_BYTES, extract};
pub use fixtures::{FixtureSet, load_jsonl_frames};
pub use label::{MAX_LABEL_FRAME_BYTES, MIN_LABEL_FRAME_BYTES, Measurement, measure};
pub use model::{
    AlwaysAttempt, CORE_SAVINGS_RULE_ID, DEFAULT_MIN_COMPRESS_BYTES, DefaultSizeRule, FEATURE_SET,
    LABEL_ID, MAX_ARTIFACT_BYTES, MODEL_SCHEMA, MODEL_VERSION, Model, NeverAttempt, Provenance,
    QUALIFICATION_NOT_CLAIMED,
};
pub use train::{MAX_EPOCHS, MAX_TRAIN_SAMPLE_EPOCHS, MAX_TRAIN_SAMPLES, TrainConfig};
