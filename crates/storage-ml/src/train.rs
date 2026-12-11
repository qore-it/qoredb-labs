//! Bounded offline CPU training with Burn.
//!
//! Training is a full-batch linear regression on already-computed bounded
//! features. No user text, identifiers or payload bytes enter the model: the
//! parameters are only a small vector of weights plus feature normalization
//! statistics.

use burn::prelude::Device;
use burn::tensor::{Tensor, TensorData};

use crate::error::TrainError;
use crate::features::{FEATURE_COUNT, FeatureVector};

/// Default number of full-batch epochs for calibration.
pub const DEFAULT_EPOCHS: usize = 600;

/// Default learning rate for the Burn SGD update.
pub const DEFAULT_LEARNING_RATE: f64 = 0.15;

/// Hard cap on epochs accepted by one training run.
pub const MAX_EPOCHS: usize = 2_000;

/// Hard cap on `samples * epochs` work accepted by one training run.
pub const MAX_TRAIN_SAMPLE_EPOCHS: u64 = 20_000_000;

/// Largest number of bounded rows accepted by one training run.
pub const MAX_TRAIN_SAMPLES: usize = 100_000;

/// Deterministic training settings.
#[derive(Debug, Clone, Copy)]
pub struct TrainConfig {
    pub epochs: usize,
    pub learning_rate: f64,
    pub seed: u64,
}

impl Default for TrainConfig {
    fn default() -> Self {
        Self {
            epochs: DEFAULT_EPOCHS,
            learning_rate: DEFAULT_LEARNING_RATE,
            seed: 0x51A7_2026,
        }
    }
}

impl TrainConfig {
    fn validate(&self) -> Result<(), TrainError> {
        if self.epochs == 0 {
            return Err(TrainError::InvalidConfig {
                detail: "epochs must be positive".into(),
            });
        }
        if self.epochs > MAX_EPOCHS {
            return Err(TrainError::InvalidConfig {
                detail: format!("epochs must not exceed {MAX_EPOCHS}"),
            });
        }
        if !self.learning_rate.is_finite() || self.learning_rate <= 0.0 {
            return Err(TrainError::InvalidConfig {
                detail: "learning_rate must be finite and positive".into(),
            });
        }
        Ok(())
    }
}

/// Linear parameters learned by Burn, with the training normalization.
#[derive(Debug, Clone)]
pub(crate) struct TrainedLinear {
    pub mean: Vec<f32>,
    pub scale: Vec<f32>,
    pub weights: Vec<f32>,
    pub bias: f32,
    pub initial_loss: f32,
    pub final_loss: f32,
}

fn cpu_device() -> Device {
    Device::flex()
}

/// Train a linear savings-ratio predictor with Burn on the CPU.
///
/// `features` and `targets` must have the same non-zero length. Targets are
/// actual measured LZ4 savings ratios in `-1.0..=1.0`.
pub(crate) fn train_linear(
    features: &[FeatureVector],
    targets: &[f32],
    config: &TrainConfig,
) -> Result<TrainedLinear, TrainError> {
    config.validate()?;
    if features.is_empty() {
        return Err(TrainError::EmptyDataset);
    }
    if features.len() > MAX_TRAIN_SAMPLES {
        return Err(TrainError::InvalidConfig {
            detail: format!(
                "training set has {} rows (maximum {MAX_TRAIN_SAMPLES})",
                features.len()
            ),
        });
    }
    let work = (features.len() as u64)
        .checked_mul(config.epochs as u64)
        .ok_or_else(|| TrainError::InvalidConfig {
            detail: "training work budget overflowed".into(),
        })?;
    if work > MAX_TRAIN_SAMPLE_EPOCHS {
        return Err(TrainError::InvalidConfig {
            detail: format!("training work {work} sample-epochs exceeds {MAX_TRAIN_SAMPLE_EPOCHS}"),
        });
    }
    if features.len() != targets.len() {
        return Err(TrainError::MismatchedLengths {
            features: features.len(),
            targets: targets.len(),
        });
    }
    if targets.iter().any(|value| !value.is_finite()) {
        return Err(TrainError::InvalidConfig {
            detail: "targets must be finite".into(),
        });
    }

    let rows = features.len();
    let (mean, scale) = normalization(features);
    let mut x_flat = Vec::with_capacity(rows * FEATURE_COUNT);
    for row in features {
        for (index, value) in row.iter().enumerate() {
            x_flat.push((value - mean[index]) / scale[index]);
        }
    }
    if x_flat.iter().any(|value| !value.is_finite()) {
        return Err(TrainError::InvalidConfig {
            detail: "normalized features are not finite".into(),
        });
    }

    let device = cpu_device().autodiff();
    device.seed(config.seed);
    let x = Tensor::<2>::from_data(TensorData::new(x_flat, vec![rows, FEATURE_COUNT]), &device);
    let y = Tensor::<2>::from_data(TensorData::new(targets.to_vec(), vec![rows, 1]), &device);

    let mut weights = vec![0f32; FEATURE_COUNT];
    let mut bias = 0f32;
    let initial_loss = regression_loss(&x, &y, &weights, bias, &device);

    for _ in 0..config.epochs {
        // Burn autodiff needs a fresh leaf parameter each step; the update is
        // applied to host scalars so no non-leaf tensor is re-tracked.
        let weight = Tensor::<2>::from_data(
            TensorData::new(weights.clone(), vec![FEATURE_COUNT, 1]),
            &device,
        )
        .require_grad();
        let bias_tensor =
            Tensor::<2>::from_data(TensorData::new(vec![bias], vec![1, 1]), &device).require_grad();

        let prediction = x.clone().matmul(weight.clone()) + bias_tensor.clone().expand([rows, 1]);
        let loss = (prediction - y.clone()).powf_scalar(2.0).mean();

        let gradients = loss.backward();
        let weight_gradient = weight.grad(&gradients).ok_or(TrainError::GradientMissing)?;
        let bias_gradient = bias_tensor
            .grad(&gradients)
            .ok_or(TrainError::GradientMissing)?;
        let weight_gradient = tensor_values(weight_gradient, "weight gradient")?;
        let bias_gradient = tensor_values(bias_gradient, "bias gradient")?;

        for (value, gradient) in weights.iter_mut().zip(weight_gradient) {
            *value -= config.learning_rate as f32 * gradient;
        }
        bias -= config.learning_rate as f32
            * bias_gradient
                .first()
                .copied()
                .ok_or(TrainError::GradientMissing)?;
    }

    let final_loss = regression_loss(&x, &y, &weights, bias, &device);
    if !initial_loss.is_finite() || !final_loss.is_finite() {
        return Err(TrainError::NonFiniteModel { field: "loss" });
    }
    if weights.iter().any(|value| !value.is_finite()) {
        return Err(TrainError::NonFiniteModel { field: "weights" });
    }
    if !bias.is_finite() {
        return Err(TrainError::NonFiniteModel { field: "bias" });
    }

    Ok(TrainedLinear {
        mean,
        scale,
        weights,
        bias,
        initial_loss,
        final_loss,
    })
}

fn tensor_values(tensor: Tensor<2>, field: &'static str) -> Result<Vec<f32>, TrainError> {
    let data = tensor.into_data();
    Ok(data
        .as_slice::<f32>()
        .map_err(|error| TrainError::Backend {
            detail: format!("cannot read {field}: {error}"),
        })?
        .to_vec())
}

fn regression_loss(
    x: &Tensor<2>,
    target: &Tensor<2>,
    weights: &[f32],
    bias: f32,
    device: &Device,
) -> f32 {
    let rows = target.dims()[0];
    let weight = Tensor::<2>::from_data(
        TensorData::new(weights.to_vec(), vec![FEATURE_COUNT, 1]),
        device,
    );
    let bias = Tensor::<2>::from_data(TensorData::new(vec![bias], vec![1, 1]), device);
    let prediction = x.clone().matmul(weight) + bias.expand([rows, 1]);
    (prediction - target.clone())
        .powf_scalar(2.0)
        .mean()
        .into_scalar::<f32>()
}

fn normalization(features: &[FeatureVector]) -> (Vec<f32>, Vec<f32>) {
    let count = features.len() as f64;
    let mut mean = vec![0f64; FEATURE_COUNT];
    for row in features {
        for (index, value) in row.iter().enumerate() {
            mean[index] += *value as f64;
        }
    }
    for value in &mut mean {
        *value /= count;
    }

    let mut variance = [0f64; FEATURE_COUNT];
    for row in features {
        for (index, value) in row.iter().enumerate() {
            let delta = *value as f64 - mean[index];
            variance[index] += delta * delta;
        }
    }

    let mut mean_out = Vec::with_capacity(FEATURE_COUNT);
    let mut scale_out = Vec::with_capacity(FEATURE_COUNT);
    for index in 0..FEATURE_COUNT {
        mean_out.push(mean[index] as f32);
        let standard_deviation = (variance[index] / count).sqrt();
        let scale = if standard_deviation.is_finite() && standard_deviation > 1e-6 {
            standard_deviation as f32
        } else {
            1.0
        };
        scale_out.push(scale);
    }
    (mean_out, scale_out)
}

/// Burn forward pass used only to check parity with serving arithmetic.
#[cfg(test)]
pub(crate) fn burn_forward(
    features: &[FeatureVector],
    mean: &[f32],
    scale: &[f32],
    weights: &[f32],
    bias: f32,
) -> Vec<f32> {
    let rows = features.len();
    let mut flat = Vec::with_capacity(rows * FEATURE_COUNT);
    for row in features {
        for (index, value) in row.iter().enumerate() {
            flat.push((value - mean[index]) / scale[index]);
        }
    }
    let device = cpu_device();
    let x = Tensor::<2>::from_data(TensorData::new(flat, vec![rows, FEATURE_COUNT]), &device);
    let weight = Tensor::<2>::from_data(
        TensorData::new(weights.to_vec(), vec![FEATURE_COUNT, 1]),
        &device,
    );
    let bias = Tensor::<2>::from_data(TensorData::new(vec![bias], vec![1, 1]), &device);
    let prediction = x.matmul(weight) + bias.expand([rows, 1]);
    let data = prediction.into_data();
    data.as_slice::<f32>()
        .expect("test prediction should be readable")
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_rows() -> (Vec<FeatureVector>, Vec<f32>) {
        let mut features = Vec::new();
        let mut targets = Vec::new();
        for index in 0..96usize {
            let signal = (index % 24) as f32 / 23.0;
            let mut row = [0.0f32; FEATURE_COUNT];
            row[0] = signal;
            row[1] = (index % 7) as f32 / 7.0;
            row[2] = (index % 5) as f32 / 5.0;
            row[3] = 1.0 - signal;
            row[4] = (index % 3) as f32 / 3.0;
            row[5] = (index % 11) as f32 / 11.0;
            row[6] = signal * 0.5;
            row[7] = signal * 0.25;
            features.push(row);
            targets.push(0.6 * signal - 0.05);
        }
        (features, targets)
    }

    #[test]
    fn burn_training_reduces_loss_and_stays_finite() {
        let (features, targets) = synthetic_rows();
        let config = TrainConfig {
            epochs: 400,
            learning_rate: 0.2,
            seed: 7,
        };
        let trained = train_linear(&features, &targets, &config).expect("training should succeed");
        assert!(trained.initial_loss.is_finite());
        assert!(trained.final_loss.is_finite());
        assert!(
            trained.final_loss < trained.initial_loss,
            "loss should decrease: {} -> {}",
            trained.initial_loss,
            trained.final_loss
        );
        assert!(trained.weights.iter().all(|value| value.is_finite()));
        assert!(trained.bias.is_finite());
    }

    #[test]
    fn rejects_training_budget_overflow() {
        let (features, targets) = synthetic_rows();

        let too_many_epochs = TrainConfig {
            epochs: MAX_EPOCHS + 1,
            ..TrainConfig::default()
        };
        assert!(matches!(
            train_linear(&features, &targets, &too_many_epochs),
            Err(TrainError::InvalidConfig { .. })
        ));

        let rows = MAX_TRAIN_SAMPLES;
        let features = vec![[0.0f32; FEATURE_COUNT]; rows];
        let targets = vec![0.0f32; rows];
        let over_work_budget = TrainConfig {
            epochs: (MAX_TRAIN_SAMPLE_EPOCHS as usize / rows) + 1,
            ..TrainConfig::default()
        };
        assert!(matches!(
            train_linear(&features, &targets, &over_work_budget),
            Err(TrainError::InvalidConfig { .. })
        ));
    }

    #[test]
    fn serving_dot_product_matches_burn_forward() {
        let (features, targets) = synthetic_rows();
        let config = TrainConfig {
            epochs: 200,
            learning_rate: 0.2,
            seed: 11,
        };
        let trained = train_linear(&features, &targets, &config).expect("training should succeed");
        let burn = burn_forward(
            &features,
            &trained.mean,
            &trained.scale,
            &trained.weights,
            trained.bias,
        );

        for (row, expected) in features.iter().zip(burn) {
            let mut actual = trained.bias as f64;
            for index in 0..FEATURE_COUNT {
                actual += trained.weights[index] as f64
                    * ((row[index] as f64 - trained.mean[index] as f64)
                        / trained.scale[index] as f64);
            }
            let actual = actual as f32;
            assert!(
                (actual - expected).abs() < 1e-3,
                "Burn and serving arithmetic diverged: {actual} vs {expected}"
            );
        }
    }
}
