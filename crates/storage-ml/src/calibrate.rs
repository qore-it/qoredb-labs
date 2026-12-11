//! Calibration and held-out evaluation of the learned physical storage policy.
//!
//! Calibration is explicit and offline. It never loads a model into a running
//! store, never writes a model artifact unless the caller names an output path
//! and never claims production qualification. Synthetic fixtures are screening
//! only; representative traces need their own review.

use std::collections::BTreeMap;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::error::CalibrationError;
use crate::eval::{RuleComparison, compare_with_default};
use crate::label;
use crate::model::{CORE_SAVINGS_RULE_ID, Model, Provenance};
use crate::train::{MAX_TRAIN_SAMPLES, TrainConfig, train_linear};

/// Calibration settings. The decision threshold is a predicted savings ratio;
/// the product core's absolute savings rule remains authoritative.
#[derive(Debug, Clone, Copy)]
pub struct CalibrationConfig {
    pub train: TrainConfig,
    pub attempt_threshold: f32,
    pub provenance: Provenance,
}

impl Default for CalibrationConfig {
    fn default() -> Self {
        Self {
            train: TrainConfig::default(),
            attempt_threshold: 0.05,
            provenance: Provenance::CallerSuppliedUnverified,
        }
    }
}

/// Held-out comparison and training summary. This is evidence about a bounded
/// offline experiment, not a qualification result.
#[derive(Debug, Clone, Serialize)]
pub struct CalibrationReport {
    pub provenance: Provenance,
    pub qualification: &'static str,
    pub screening_only: bool,
    pub train_samples: usize,
    pub train_frames_skipped_below_min: usize,
    pub heldout_samples: usize,
    pub min_frame_bytes: usize,
    pub max_trained_frame_bytes: usize,
    pub savings_rule: &'static str,
    pub attempt_threshold: f32,
    pub epochs: usize,
    pub learning_rate: f64,
    pub initial_loss: f32,
    pub final_loss: f32,
    pub loss_reduced: bool,
    pub model_beats_default: bool,
    pub comparison: RuleComparison,
    pub note: &'static str,
}

impl CalibrationReport {
    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

/// Train a model on `train_frames` and evaluate it on separate `heldout_frames`.
///
/// Every eligible training frame is measured with real LZ4 block compression
/// before training. Frames below `qoredb::MIN_COMPRESSION_BYTES` are skipped
/// because the core never attempts them. The returned model is always a
/// screening artifact: saving it is an explicit caller action, and using it in
/// a store is a separate opt-in.
pub fn calibrate(
    train_frames: &[Vec<u8>],
    heldout_frames: &[Vec<u8>],
    config: &CalibrationConfig,
) -> Result<(Model, CalibrationReport), CalibrationError> {
    if train_frames.is_empty() {
        return Err(CalibrationError::EmptyTrainingSet);
    }
    if heldout_frames.is_empty() {
        return Err(CalibrationError::EmptyHeldoutSet);
    }
    if train_frames.len() > MAX_TRAIN_SAMPLES || heldout_frames.len() > MAX_TRAIN_SAMPLES {
        return Err(CalibrationError::TooManyFrames {
            count: train_frames.len().max(heldout_frames.len()),
            max: MAX_TRAIN_SAMPLES,
        });
    }
    reject_cross_split_duplicates(train_frames, heldout_frames)?;
    if !config.attempt_threshold.is_finite() || !(0.0..=1.0).contains(&config.attempt_threshold) {
        return Err(CalibrationError::InvalidThreshold {
            value: config.attempt_threshold,
        });
    }

    let mut features = Vec::with_capacity(train_frames.len());
    let mut targets = Vec::with_capacity(train_frames.len());
    let mut skipped_below_min = 0usize;
    let mut max_trained_frame_bytes = 0usize;
    for frame in train_frames {
        // The core never attempts compression below its minimum frame size, so
        // those frames are outside this policy's decision domain.
        if frame.len() < qoredb::MIN_COMPRESSION_BYTES {
            skipped_below_min += 1;
            continue;
        }
        let measurement = label::measure(frame)?;
        features.push(crate::features::extract(frame));
        targets.push(measurement.savings_ratio);
        if frame.len() > max_trained_frame_bytes {
            max_trained_frame_bytes = frame.len();
        }
    }
    if features.is_empty() {
        return Err(CalibrationError::EmptyTrainingSet);
    }

    let trained = train_linear(&features, &targets, &config.train)?;
    let model = Model::from_trained(
        &trained,
        config.attempt_threshold,
        config.provenance,
        features.len(),
        max_trained_frame_bytes,
        &config.train,
    )?;

    for frame in heldout_frames {
        if model.predict_savings_ratio(frame).is_none() {
            return Err(CalibrationError::Model(
                crate::error::ModelError::NonFinite {
                    field: "prediction",
                    index: 0,
                },
            ));
        }
    }

    let comparison = compare_with_default(&model, heldout_frames)?;
    let model_beats_default = comparison.model.realized_savings_bytes
        >= comparison.default_size_rule.realized_savings_bytes
        && comparison.model.attempts <= comparison.default_size_rule.attempts
        && (comparison.model.realized_savings_bytes
            > comparison.default_size_rule.realized_savings_bytes
            || comparison.model.attempts < comparison.default_size_rule.attempts);

    let report = CalibrationReport {
        provenance: config.provenance,
        qualification: crate::model::QUALIFICATION_NOT_CLAIMED,
        screening_only: true,
        train_samples: features.len(),
        train_frames_skipped_below_min: skipped_below_min,
        heldout_samples: heldout_frames.len(),
        min_frame_bytes: qoredb::MIN_COMPRESSION_BYTES,
        max_trained_frame_bytes,
        savings_rule: CORE_SAVINGS_RULE_ID,
        attempt_threshold: config.attempt_threshold,
        epochs: config.train.epochs,
        learning_rate: config.train.learning_rate,
        initial_loss: trained.initial_loss,
        final_loss: trained.final_loss,
        loss_reduced: trained.final_loss < trained.initial_loss,
        model_beats_default,
        comparison,
        note: "screening only: not representative-trace evidence and not a G09 or production qualification claim",
    };

    Ok((model, report))
}

fn reject_cross_split_duplicates(
    train_frames: &[Vec<u8>],
    heldout_frames: &[Vec<u8>],
) -> Result<(), CalibrationError> {
    let mut train_by_digest: BTreeMap<[u8; 32], Vec<usize>> = BTreeMap::new();
    for (index, frame) in train_frames.iter().enumerate() {
        train_by_digest
            .entry(frame_digest(frame))
            .or_default()
            .push(index);
    }
    for (heldout_index, frame) in heldout_frames.iter().enumerate() {
        let Some(candidates) = train_by_digest.get(&frame_digest(frame)) else {
            continue;
        };
        for &train_index in candidates {
            if train_frames[train_index] == *frame {
                return Err(CalibrationError::DuplicateAcrossSplit {
                    train_index,
                    heldout_index,
                });
            }
        }
    }
    Ok(())
}

fn frame_digest(frame: &[u8]) -> [u8; 32] {
    let digest = Sha256::digest(frame);
    let mut bytes = [0u8; 32];
    bytes.copy_from_slice(&digest);
    bytes
}
