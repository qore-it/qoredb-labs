//! Strict versioned linear model artifact and its `CompressionPolicy` use.
//!
//! The artifact stores only feature names, normalization statistics and a
//! linear savings-ratio predictor. It never stores frame bytes, user text,
//! identifiers or telemetry. Loading rejects unknown fields, unsupported
//! versions, dimension mismatches and every non-finite parameter. A refused
//! artifact is never used to weaken data handling: the policy simply refuses
//! to attempt compression.

use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::artifact::{Artifact, TrainingMetadata, validate};
use crate::error::ModelError;
use crate::features::{FEATURE_COUNT, FEATURE_NAMES, FeatureVector};
use crate::train::TrainedLinear;

/// Artifact schema identifier.
pub const MODEL_SCHEMA: &str = "qoredb.storage-ml.linear";
/// Artifact schema version accepted by this build.
pub const MODEL_VERSION: u32 = 2;
/// Feature-set identifier accepted by this build.
pub const FEATURE_SET: &str = "qoredb-frame-stats-v1";
/// Label identifier recorded during calibration.
pub const LABEL_ID: &str = "lz4-block-real-savings-ratio-v1";
/// Product core savings-rule identifier recorded in the artifact.
pub const CORE_SAVINGS_RULE_ID: &str = "qoredb-min-compression-savings-v1";
/// Fixed value that prevents an artifact from claiming production qualification.
pub const QUALIFICATION_NOT_CLAIMED: &str = "not-qualified";
/// Largest artifact accepted by [`Model::load`].
pub const MAX_ARTIFACT_BYTES: u64 = 1024 * 1024;

/// Deterministic default compression rule: attempt at or above 1024 bytes.
pub const DEFAULT_MIN_COMPRESS_BYTES: usize = 1024;

/// How a model's training fixtures were obtained.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Provenance {
    /// Generated fixtures used only to screen the learning path.
    SyntheticScreeningOnly,
    /// Caller-supplied fixtures that have not been reviewed as representative.
    CallerSuppliedUnverified,
}

impl Provenance {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SyntheticScreeningOnly => "synthetic-screening-only",
            Self::CallerSuppliedUnverified => "caller-supplied-unverified",
        }
    }
}

/// A validated, versioned linear compression policy.
#[derive(Debug, Clone)]
pub struct Model {
    artifact: Artifact,
}

impl Model {
    /// Load and strictly validate a model artifact from `path`.
    ///
    /// The read is bounded by [`MAX_ARTIFACT_BYTES`]. Any I/O, JSON, schema,
    /// dimension or finiteness failure refuses the artifact.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ModelError> {
        let path = path.as_ref();
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_ARTIFACT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_ARTIFACT_BYTES {
            return Err(ModelError::ArtifactTooLarge {
                len: bytes.len() as u64,
                max: MAX_ARTIFACT_BYTES,
            });
        }
        let text = String::from_utf8(bytes).map_err(|error| ModelError::InvalidValue {
            field: "artifact",
            detail: format!("artifact is not UTF-8: {error}"),
        })?;
        Self::from_json(&text)
    }

    /// Parse and strictly validate an artifact from JSON.
    pub fn from_json(text: &str) -> Result<Self, ModelError> {
        if text.len() as u64 > MAX_ARTIFACT_BYTES {
            return Err(ModelError::ArtifactTooLarge {
                len: text.len() as u64,
                max: MAX_ARTIFACT_BYTES,
            });
        }
        let artifact: Artifact = serde_json::from_str(text)?;
        validate(&artifact)?;
        Ok(Self { artifact })
    }

    /// Serialize this model as a stable, pretty-printed artifact.
    pub fn to_json(&self) -> Result<String, ModelError> {
        Ok(serde_json::to_string_pretty(&self.artifact)?)
    }

    /// Write this model artifact to `path`.
    pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ModelError> {
        std::fs::write(path, self.to_json()?)?;
        Ok(())
    }

    /// Predicted actual LZ4 savings ratio for a canonical frame.
    ///
    /// Returns `None` when the prediction is not finite. The caller must treat
    /// `None` as a refusal, never as permission to alter stored data.
    pub fn predict_savings_ratio(&self, plain: &[u8]) -> Option<f32> {
        let features = crate::features::extract(plain);
        self.predict_features(&features)
    }

    /// Predicted actual LZ4 savings ratio from bounded features.
    pub fn predict_features(&self, features: &FeatureVector) -> Option<f32> {
        let mut value = self.artifact.bias as f64;
        for index in 0..FEATURE_COUNT {
            let mean = self.artifact.mean[index] as f64;
            let scale = self.artifact.scale[index] as f64;
            let weight = self.artifact.weights[index] as f64;
            let normalized = (features[index] as f64 - mean) / scale;
            value += weight * normalized;
        }
        let value = value as f32;
        value.is_finite().then_some(value)
    }

    /// Savings ratio at which the policy attempts compression.
    pub fn attempt_threshold(&self) -> f32 {
        self.artifact.attempt_threshold
    }

    /// How the calibration fixtures were obtained.
    pub fn provenance(&self) -> Provenance {
        self.artifact.training.provenance
    }

    /// Always true for artifacts produced by this crate's calibration path.
    pub fn is_screening_only(&self) -> bool {
        self.artifact.training.screening_only
    }

    /// Number of bounded frames used for training.
    pub fn training_samples(&self) -> usize {
        self.artifact.training.samples
    }

    /// Largest plain frame used to produce measured training labels.
    pub fn max_trained_frame_bytes(&self) -> usize {
        self.artifact.training.max_frame_bytes
    }

    /// Final full-batch training loss.
    pub fn final_training_loss(&self) -> f32 {
        self.artifact.training.final_loss
    }

    /// Linear weights, in [`crate::FEATURE_NAMES`] order.
    pub fn weights(&self) -> &[f32] {
        &self.artifact.weights
    }

    /// Feature means recorded during training.
    pub fn feature_mean(&self) -> &[f32] {
        &self.artifact.mean
    }

    /// Feature scales recorded during training.
    pub fn feature_scale(&self) -> &[f32] {
        &self.artifact.scale
    }

    /// Linear bias recorded during training.
    pub fn bias(&self) -> f32 {
        self.artifact.bias
    }

    pub(crate) fn from_trained(
        trained: &TrainedLinear,
        attempt_threshold: f32,
        provenance: Provenance,
        samples: usize,
        max_frame_bytes: usize,
        config: &crate::train::TrainConfig,
    ) -> Result<Self, ModelError> {
        let artifact = Artifact {
            schema: MODEL_SCHEMA.to_owned(),
            version: MODEL_VERSION,
            feature_set: FEATURE_SET.to_owned(),
            feature_names: FEATURE_NAMES
                .iter()
                .map(|name| (*name).to_owned())
                .collect(),
            num_features: FEATURE_COUNT,
            mean: trained.mean.clone(),
            scale: trained.scale.clone(),
            weights: trained.weights.clone(),
            bias: trained.bias,
            attempt_threshold,
            training: TrainingMetadata {
                label: LABEL_ID.to_owned(),
                qualification: QUALIFICATION_NOT_CLAIMED.to_owned(),
                provenance,
                screening_only: true,
                min_frame_bytes: qoredb::MIN_COMPRESSION_BYTES,
                max_frame_bytes,
                savings_rule: CORE_SAVINGS_RULE_ID.to_owned(),
                samples,
                epochs: config.epochs,
                learning_rate: config.learning_rate,
                initial_loss: trained.initial_loss,
                final_loss: trained.final_loss,
            },
        };
        validate(&artifact)?;
        Ok(Self { artifact })
    }
}

impl qoredb::CompressionPolicy for Model {
    fn try_compress(&self, plain: &[u8]) -> bool {
        if plain.len() < qoredb::MIN_COMPRESSION_BYTES {
            return false;
        }
        // Frames beyond the measured training envelope have no validated
        // evidence; fall back to the deterministic core rule rather than
        // extrapolating the learned prediction.
        if plain.len() > self.artifact.training.max_frame_bytes {
            return plain.len() >= DEFAULT_MIN_COMPRESS_BYTES;
        }
        let Some(predicted_ratio) = self.predict_savings_ratio(plain) else {
            return false;
        };
        if !predicted_ratio.is_finite() || predicted_ratio < self.artifact.attempt_threshold {
            return false;
        }
        let predicted_savings = predicted_ratio * plain.len() as f32;
        predicted_savings >= qoredb::minimum_compression_savings(plain.len()) as f32
    }
}

/// The deterministic default rule: attempt at or above 1024 bytes.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultSizeRule;

impl qoredb::CompressionPolicy for DefaultSizeRule {
    fn try_compress(&self, plain: &[u8]) -> bool {
        plain.len() >= DEFAULT_MIN_COMPRESS_BYTES
    }
}

/// A policy that always attempts; useful only for offline rule comparison.
#[derive(Debug, Clone, Copy, Default)]
pub struct AlwaysAttempt;

impl qoredb::CompressionPolicy for AlwaysAttempt {
    fn try_compress(&self, _plain: &[u8]) -> bool {
        true
    }
}

/// A policy that never attempts; useful only for offline baseline comparison.
#[derive(Debug, Clone, Copy, Default)]
pub struct NeverAttempt;

impl qoredb::CompressionPolicy for NeverAttempt {
    fn try_compress(&self, _plain: &[u8]) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_model() -> Model {
        Model {
            artifact: Artifact {
                schema: MODEL_SCHEMA.into(),
                version: MODEL_VERSION,
                feature_set: FEATURE_SET.into(),
                feature_names: FEATURE_NAMES.iter().map(|name| (*name).into()).collect(),
                num_features: FEATURE_COUNT,
                mean: vec![0.0; FEATURE_COUNT],
                scale: vec![1.0; FEATURE_COUNT],
                weights: vec![0.1; FEATURE_COUNT],
                bias: 0.0,
                attempt_threshold: 0.05,
                training: TrainingMetadata {
                    label: LABEL_ID.into(),
                    qualification: QUALIFICATION_NOT_CLAIMED.into(),
                    provenance: Provenance::SyntheticScreeningOnly,
                    screening_only: true,
                    min_frame_bytes: qoredb::MIN_COMPRESSION_BYTES,
                    max_frame_bytes: crate::label::MAX_LABEL_FRAME_BYTES,
                    savings_rule: CORE_SAVINGS_RULE_ID.into(),
                    samples: 1,
                    epochs: 1,
                    learning_rate: 0.1,
                    initial_loss: 1.0,
                    final_loss: 0.5,
                },
            },
        }
    }

    #[test]
    fn short_frames_and_nonfinite_features_refuse_compression() {
        let model = sample_model();
        assert!(!qoredb::CompressionPolicy::try_compress(&model, b"short"));
        let mut features = [0.0f32; FEATURE_COUNT];
        features[0] = f32::NAN;
        assert!(model.predict_features(&features).is_none());
    }

    #[test]
    fn frames_beyond_the_trained_envelope_use_the_default_rule() {
        let mut model = sample_model();
        model.artifact.training.max_frame_bytes = 2048;
        model.artifact.weights = vec![-100.0; FEATURE_COUNT];
        model.artifact.bias = -100.0;

        assert!(!qoredb::CompressionPolicy::try_compress(
            &model,
            &vec![b'a'; 2048]
        ));
        assert!(
            qoredb::CompressionPolicy::try_compress(&model, &vec![b'a'; 4096]),
            "large frames without trained evidence must fall back to the 1024-byte rule"
        );
    }
}
