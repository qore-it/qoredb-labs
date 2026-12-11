//! Strict artifact structure and validation.
//!
//! Unknown fields, versions, feature sets, dimensions and non-finite values
//! are rejected. Validation is independent of I/O so it covers both artifacts
//! read from disk and artifacts produced by calibration.

use serde::{Deserialize, Serialize};

use crate::error::ModelError;
use crate::features::{FEATURE_COUNT, FEATURE_NAMES};
use crate::label::MAX_LABEL_FRAME_BYTES;
use crate::model::{
    CORE_SAVINGS_RULE_ID, FEATURE_SET, LABEL_ID, MODEL_SCHEMA, MODEL_VERSION, Provenance,
    QUALIFICATION_NOT_CLAIMED,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Artifact {
    pub(crate) schema: String,
    pub(crate) version: u32,
    pub(crate) feature_set: String,
    pub(crate) feature_names: Vec<String>,
    pub(crate) num_features: usize,
    pub(crate) mean: Vec<f32>,
    pub(crate) scale: Vec<f32>,
    pub(crate) weights: Vec<f32>,
    pub(crate) bias: f32,
    pub(crate) attempt_threshold: f32,
    pub(crate) training: TrainingMetadata,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrainingMetadata {
    pub(crate) label: String,
    pub(crate) qualification: String,
    pub(crate) provenance: Provenance,
    pub(crate) screening_only: bool,
    pub(crate) min_frame_bytes: usize,
    pub(crate) max_frame_bytes: usize,
    pub(crate) savings_rule: String,
    pub(crate) samples: usize,
    pub(crate) epochs: usize,
    pub(crate) learning_rate: f64,
    pub(crate) initial_loss: f32,
    pub(crate) final_loss: f32,
}

pub(crate) fn validate(artifact: &Artifact) -> Result<(), ModelError> {
    if artifact.schema != MODEL_SCHEMA {
        return Err(ModelError::UnsupportedSchema {
            found: artifact.schema.clone(),
        });
    }
    if artifact.version != MODEL_VERSION {
        return Err(ModelError::UnsupportedVersion {
            found: artifact.version,
        });
    }
    if artifact.feature_set != FEATURE_SET {
        return Err(ModelError::UnsupportedFeatureSet {
            found: artifact.feature_set.clone(),
        });
    }
    if artifact.feature_names.len() != FEATURE_COUNT
        || artifact
            .feature_names
            .iter()
            .zip(FEATURE_NAMES)
            .any(|(found, expected)| found != expected)
    {
        return Err(ModelError::FeatureNamesMismatch);
    }
    if artifact.num_features != FEATURE_COUNT {
        return Err(ModelError::DimensionMismatch {
            field: "num_features",
            expected: FEATURE_COUNT,
            found: artifact.num_features,
        });
    }
    validate_len("mean", &artifact.mean)?;
    validate_len("scale", &artifact.scale)?;
    validate_len("weights", &artifact.weights)?;
    validate_finite("mean", &artifact.mean)?;
    validate_finite("scale", &artifact.scale)?;
    validate_finite("weights", &artifact.weights)?;
    if artifact.scale.iter().any(|scale| *scale <= 0.0) {
        return Err(ModelError::InvalidValue {
            field: "scale",
            detail: "every scale must be positive".into(),
        });
    }
    validate_scalar("bias", artifact.bias)?;
    validate_scalar("attempt_threshold", artifact.attempt_threshold)?;
    if !(0.0..=1.0).contains(&artifact.attempt_threshold) {
        return Err(ModelError::InvalidValue {
            field: "attempt_threshold",
            detail: "must be in 0.0..=1.0".into(),
        });
    }

    let training = &artifact.training;
    if training.label != LABEL_ID {
        return Err(ModelError::InvalidValue {
            field: "training.label",
            detail: format!("unexpected label {:?}", training.label),
        });
    }
    if training.qualification != QUALIFICATION_NOT_CLAIMED {
        return Err(ModelError::InvalidValue {
            field: "training.qualification",
            detail: "artifact must not claim qualification".into(),
        });
    }
    if !training.screening_only {
        return Err(ModelError::InvalidValue {
            field: "training.screening_only",
            detail: "this build only accepts screening artifacts".into(),
        });
    }
    if training.samples == 0 {
        return Err(ModelError::InvalidValue {
            field: "training.samples",
            detail: "must be positive".into(),
        });
    }
    if training.min_frame_bytes != qoredb::MIN_COMPRESSION_BYTES {
        return Err(ModelError::InvalidValue {
            field: "training.min_frame_bytes",
            detail: format!(
                "artifact was trained for {} bytes but this core requires {}",
                training.min_frame_bytes,
                qoredb::MIN_COMPRESSION_BYTES
            ),
        });
    }
    if training.max_frame_bytes < training.min_frame_bytes
        || training.max_frame_bytes > MAX_LABEL_FRAME_BYTES
    {
        return Err(ModelError::InvalidValue {
            field: "training.max_frame_bytes",
            detail: format!(
                "must be in {}..={MAX_LABEL_FRAME_BYTES}",
                training.min_frame_bytes
            ),
        });
    }
    if training.savings_rule != CORE_SAVINGS_RULE_ID {
        return Err(ModelError::InvalidValue {
            field: "training.savings_rule",
            detail: format!("unexpected savings rule {:?}", training.savings_rule),
        });
    }
    if training.epochs == 0 {
        return Err(ModelError::InvalidValue {
            field: "training.epochs",
            detail: "must be positive".into(),
        });
    }
    if !training.learning_rate.is_finite() || training.learning_rate <= 0.0 {
        return Err(ModelError::InvalidValue {
            field: "training.learning_rate",
            detail: "must be finite and positive".into(),
        });
    }
    validate_scalar("training.initial_loss", training.initial_loss)?;
    validate_scalar("training.final_loss", training.final_loss)?;
    if training.initial_loss < 0.0 || training.final_loss < 0.0 {
        return Err(ModelError::InvalidValue {
            field: "training.loss",
            detail: "losses must be non-negative".into(),
        });
    }
    Ok(())
}

fn validate_len(field: &'static str, values: &[f32]) -> Result<(), ModelError> {
    if values.len() != FEATURE_COUNT {
        return Err(ModelError::DimensionMismatch {
            field,
            expected: FEATURE_COUNT,
            found: values.len(),
        });
    }
    Ok(())
}

fn validate_finite(field: &'static str, values: &[f32]) -> Result<(), ModelError> {
    for (index, value) in values.iter().enumerate() {
        if !value.is_finite() {
            return Err(ModelError::NonFinite { field, index });
        }
    }
    Ok(())
}

fn validate_scalar(field: &'static str, value: f32) -> Result<(), ModelError> {
    if !value.is_finite() {
        return Err(ModelError::NonFinite { field, index: 0 });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::FEATURE_NAMES;

    fn valid_artifact() -> Artifact {
        Artifact {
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
                max_frame_bytes: MAX_LABEL_FRAME_BYTES,
                savings_rule: CORE_SAVINGS_RULE_ID.into(),
                samples: 10,
                epochs: 10,
                learning_rate: 0.1,
                initial_loss: 1.0,
                final_loss: 0.5,
            },
        }
    }

    #[test]
    fn rejects_nonfinite_parameters() {
        let mut artifact = valid_artifact();
        artifact.weights[3] = f32::NAN;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::NonFinite {
                field: "weights",
                index: 3
            })
        ));

        let mut artifact = valid_artifact();
        artifact.scale[0] = f32::INFINITY;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::NonFinite {
                field: "scale",
                index: 0
            })
        ));
    }

    #[test]
    fn rejects_zero_scale_and_bad_thresholds() {
        let mut artifact = valid_artifact();
        artifact.scale[2] = 0.0;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue { field: "scale", .. })
        ));

        let mut artifact = valid_artifact();
        artifact.attempt_threshold = 1.5;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue {
                field: "attempt_threshold",
                ..
            })
        ));

        let mut artifact = valid_artifact();
        artifact.training.max_frame_bytes = artifact.training.min_frame_bytes - 1;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue {
                field: "training.max_frame_bytes",
                ..
            })
        ));
    }

    #[test]
    fn rejects_wrong_core_contract_and_qualification_claims() {
        let mut artifact = valid_artifact();
        artifact.training.min_frame_bytes = 1;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue {
                field: "training.min_frame_bytes",
                ..
            })
        ));

        let mut artifact = valid_artifact();
        artifact.training.qualification = "qualified".into();
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue {
                field: "training.qualification",
                ..
            })
        ));

        let mut artifact = valid_artifact();
        artifact.training.screening_only = false;
        assert!(matches!(
            validate(&artifact),
            Err(ModelError::InvalidValue {
                field: "training.screening_only",
                ..
            })
        ));
    }
}
