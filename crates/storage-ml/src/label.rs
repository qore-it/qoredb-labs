//! Real LZ4 measurement labels for bounded training frames.
//!
//! The label is the actual block-compression result for the exact canonical
//! frame bytes, not a heuristic or expert annotation. Measurement checks the
//! round trip before reporting so a corrupt compressed result cannot become a
//! training label.

use lz4_flex::block;

use crate::error::MeasurementError;

/// Largest frame accepted as a training or calibration label.
pub const MAX_LABEL_FRAME_BYTES: usize = 64 * 1024;

/// LZ4 cannot compress independent blocks shorter than this.
pub const MIN_LABEL_FRAME_BYTES: usize = 13;

/// Actual LZ4 block measurement for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measurement {
    pub plain_len: usize,
    pub compressed_len: usize,
    pub savings_ratio: f32,
    pub savings_bytes: i64,
}

impl Measurement {
    /// Whether the product core's acceptance rule would keep this result.
    ///
    /// The frame must reach `MIN_COMPRESSION_BYTES` and save at least
    /// `minimum_compression_savings(plain_len)` bytes. This mirrors the
    /// core's enforced floor; it is not a model decision.
    pub fn worth_attempting(&self) -> bool {
        self.plain_len >= qoredb::MIN_COMPRESSION_BYTES
            && self.savings_bytes >= qoredb::minimum_compression_savings(self.plain_len) as i64
    }
}

/// Measure real LZ4 block compression for `frame`.
///
/// Input and output are bounded by [`MAX_LABEL_FRAME_BYTES`]; allocation and
/// work do not depend on any unbounded user input.
pub fn measure(frame: &[u8]) -> Result<Measurement, MeasurementError> {
    if frame.is_empty() {
        return Err(MeasurementError::Empty);
    }
    if frame.len() > MAX_LABEL_FRAME_BYTES {
        return Err(MeasurementError::TooLarge {
            len: frame.len(),
            max: MAX_LABEL_FRAME_BYTES,
        });
    }
    if frame.len() < MIN_LABEL_FRAME_BYTES {
        return Err(MeasurementError::Compression);
    }

    let capacity = block::get_maximum_output_size(frame.len());
    let mut compressed = vec![0u8; capacity];
    let compressed_len =
        block::compress_into(frame, &mut compressed).map_err(|_| MeasurementError::Compression)?;
    compressed.truncate(compressed_len);

    let mut restored = vec![0u8; frame.len()];
    let restored_len = block::decompress_into(&compressed, &mut restored)
        .map_err(|_| MeasurementError::Decompression)?;
    if restored_len != frame.len() || restored != frame {
        return Err(MeasurementError::RoundTripMismatch);
    }

    let plain_len = frame.len();
    let savings_bytes = plain_len as i64 - compressed_len as i64;
    let savings_ratio = savings_bytes as f32 / plain_len as f32;

    Ok(Measurement {
        plain_len,
        compressed_len,
        savings_ratio,
        savings_bytes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_real_lz4_labels_and_round_trips() {
        let repeated = vec![b'x'; 4096];
        let measured = measure(&repeated).expect("repeated frame should compress");
        assert!(measured.compressed_len < measured.plain_len);
        assert!(measured.savings_ratio > 0.5);

        let mut random = vec![0u8; 4096];
        let mut state = 0x9E37_79B9u32;
        for byte in &mut random {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            *byte = (state & 0xFF) as u8;
        }
        let measured = measure(&random).expect("bounded frame should label");
        assert!(measured.savings_ratio < 0.5);
    }

    #[test]
    fn rejects_unbounded_frames() {
        let frame = vec![0u8; MAX_LABEL_FRAME_BYTES + 1];
        assert!(matches!(
            measure(&frame),
            Err(MeasurementError::TooLarge { .. })
        ));
    }

    #[test]
    fn rejects_empty_and_too_small_frames() {
        assert!(matches!(measure(&[]), Err(MeasurementError::Empty)));
        assert!(matches!(
            measure(b"short"),
            Err(MeasurementError::Compression)
        ));
    }

    #[test]
    fn worth_attempting_uses_the_core_savings_floor() {
        let measurement = Measurement {
            plain_len: 4096,
            compressed_len: 3800,
            savings_ratio: 296.0 / 4096.0,
            savings_bytes: 296,
        };
        // Core floor at 4096 bytes is 256.max(4096 / 20) = 256.
        assert!(measurement.worth_attempting());

        let below = Measurement {
            plain_len: 4096,
            compressed_len: 3900,
            savings_ratio: 196.0 / 4096.0,
            savings_bytes: 196,
        };
        assert!(!below.worth_attempting());

        let small = Measurement {
            plain_len: 1023,
            compressed_len: 500,
            savings_ratio: 0.5,
            savings_bytes: 523,
        };
        assert!(!small.worth_attempting());
    }
}
