use std::fmt;

/// Failures while loading or validating a model artifact.
///
/// Loading is strict: unknown schemas, versions, feature sets and fields are
/// rejected, as are non-finite parameters. A refused artifact must never be
/// turned into a policy that would weaken durability or integrity.
#[derive(Debug)]
pub enum ModelError {
    Io(std::io::Error),
    Json(serde_json::Error),
    ArtifactTooLarge {
        len: u64,
        max: u64,
    },
    UnsupportedSchema {
        found: String,
    },
    UnsupportedVersion {
        found: u32,
    },
    UnsupportedFeatureSet {
        found: String,
    },
    FeatureNamesMismatch,
    DimensionMismatch {
        field: &'static str,
        expected: usize,
        found: usize,
    },
    NonFinite {
        field: &'static str,
        index: usize,
    },
    InvalidValue {
        field: &'static str,
        detail: String,
    },
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "model artifact I/O failed: {error}"),
            Self::Json(error) => write!(f, "model artifact JSON is invalid: {error}"),
            Self::ArtifactTooLarge { len, max } => {
                write!(
                    f,
                    "model artifact is too large: {len} bytes (maximum {max})"
                )
            }
            Self::UnsupportedSchema { found } => {
                write!(f, "unsupported model schema {found:?}")
            }
            Self::UnsupportedVersion { found } => {
                write!(f, "unsupported model artifact version {found}")
            }
            Self::UnsupportedFeatureSet { found } => {
                write!(f, "unsupported feature set {found:?}")
            }
            Self::FeatureNamesMismatch => write!(f, "model feature names do not match this build"),
            Self::DimensionMismatch {
                field,
                expected,
                found,
            } => write!(
                f,
                "model field {field:?} has {found} values, expected {expected}"
            ),
            Self::NonFinite { field, index } => {
                write!(f, "model field {field:?}[{index}] is not finite")
            }
            Self::InvalidValue { field, detail } => {
                write!(f, "model field {field:?} is invalid: {detail}")
            }
        }
    }
}

impl std::error::Error for ModelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for ModelError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for ModelError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

/// Failures while measuring an LZ4 compression label.
#[derive(Debug)]
pub enum MeasurementError {
    Empty,
    TooLarge { len: usize, max: usize },
    Compression,
    Decompression,
    RoundTripMismatch,
}

impl fmt::Display for MeasurementError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "cannot measure an empty frame"),
            Self::TooLarge { len, max } => {
                write!(
                    f,
                    "frame is too large to label: {len} bytes (maximum {max})"
                )
            }
            Self::Compression => write!(f, "LZ4 block compression failed"),
            Self::Decompression => write!(f, "LZ4 block decompression failed"),
            Self::RoundTripMismatch => write!(f, "LZ4 round trip did not reproduce the frame"),
        }
    }
}

impl std::error::Error for MeasurementError {}

/// Failures while training or calibrating a model.
#[derive(Debug)]
pub enum TrainError {
    EmptyDataset,
    MismatchedLengths { features: usize, targets: usize },
    InvalidConfig { detail: String },
    GradientMissing,
    NonFiniteModel { field: &'static str },
    Backend { detail: String },
}

impl fmt::Display for TrainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyDataset => write!(f, "cannot train on an empty dataset"),
            Self::MismatchedLengths { features, targets } => write!(
                f,
                "feature and target lengths differ: {features} vs {targets}"
            ),
            Self::InvalidConfig { detail } => write!(f, "invalid training configuration: {detail}"),
            Self::GradientMissing => write!(f, "Burn did not retain a parameter gradient"),
            Self::NonFiniteModel { field } => {
                write!(f, "trained model field {field:?} is not finite")
            }
            Self::Backend { detail } => write!(f, "Burn backend failed: {detail}"),
        }
    }
}

impl std::error::Error for TrainError {}

/// Failures while calibrating and evaluating against held-out fixtures.
#[derive(Debug)]
pub enum CalibrationError {
    EmptyTrainingSet,
    EmptyHeldoutSet,
    DuplicateAcrossSplit {
        train_index: usize,
        heldout_index: usize,
    },
    TooManyFrames {
        count: usize,
        max: usize,
    },
    Measurement(MeasurementError),
    Train(TrainError),
    Model(ModelError),
    InvalidThreshold {
        value: f32,
    },
    Policy,
}

impl fmt::Display for CalibrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTrainingSet => write!(f, "training fixture set is empty"),
            Self::EmptyHeldoutSet => write!(f, "held-out fixture set is empty"),
            Self::DuplicateAcrossSplit {
                train_index,
                heldout_index,
            } => write!(
                f,
                "held-out frame {heldout_index} duplicates training frame {train_index}; splits must not share exact frame content"
            ),
            Self::TooManyFrames { count, max } => {
                write!(f, "fixture set has {count} frames (maximum {max})")
            }
            Self::Measurement(error) => write!(f, "fixture label failed: {error}"),
            Self::Train(error) => write!(f, "training failed: {error}"),
            Self::Model(error) => write!(f, "model validation failed: {error}"),
            Self::InvalidThreshold { value } => {
                write!(
                    f,
                    "attempt threshold must be finite and in 0.0..=1.0, got {value}"
                )
            }
            Self::Policy => write!(f, "policy evaluation failed"),
        }
    }
}

impl std::error::Error for CalibrationError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Measurement(error) => Some(error),
            Self::Train(error) => Some(error),
            Self::Model(error) => Some(error),
            _ => None,
        }
    }
}

impl From<MeasurementError> for CalibrationError {
    fn from(error: MeasurementError) -> Self {
        Self::Measurement(error)
    }
}

impl From<TrainError> for CalibrationError {
    fn from(error: TrainError) -> Self {
        Self::Train(error)
    }
}

impl From<ModelError> for CalibrationError {
    fn from(error: ModelError) -> Self {
        Self::Model(error)
    }
}

/// Failures while reading JSONL fixture files.
#[derive(Debug)]
pub enum FixtureError {
    Io(std::io::Error),
    FileTooLarge { len: u64, max: u64 },
    TooManyFrames { count: usize, max: usize },
    Json(serde_json::Error),
    InvalidUtf8 { detail: String },
    MissingId { line: usize },
    InvalidHex { line: usize, detail: String },
    EmptyFrame { line: usize },
    FrameTooSmall { line: usize, len: usize, min: usize },
    FrameTooLarge { line: usize, len: usize, max: usize },
}

impl fmt::Display for FixtureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "fixture I/O failed: {error}"),
            Self::FileTooLarge { len, max } => {
                write!(f, "fixture file is too large: {len} bytes (maximum {max})")
            }
            Self::TooManyFrames { count, max } => {
                write!(f, "fixture contains {count} frames (maximum {max})")
            }
            Self::Json(error) => write!(f, "fixture JSON is invalid: {error}"),
            Self::InvalidUtf8 { detail } => write!(f, "fixture file is not UTF-8: {detail}"),
            Self::MissingId { line } => write!(f, "fixture line {line} has an empty id"),
            Self::InvalidHex { line, detail } => {
                write!(f, "fixture line {line} has invalid frame_hex: {detail}")
            }
            Self::EmptyFrame { line } => write!(f, "fixture line {line} has an empty frame"),
            Self::FrameTooSmall { line, len, min } => write!(
                f,
                "fixture line {line} frame is {len} bytes (minimum {min})"
            ),
            Self::FrameTooLarge { line, len, max } => write!(
                f,
                "fixture line {line} frame is {len} bytes (maximum {max})"
            ),
        }
    }
}

impl std::error::Error for FixtureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for FixtureError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for FixtureError {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}
