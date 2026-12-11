//! Bounded structural features of the exact canonical frame bytes.
//!
//! Features are aggregates only: no frame content, identifiers or user text is
//! retained. Extraction visits at most [`MAX_SAMPLE_BYTES`] bytes, so the cost is
//! independent of the frame size.

use std::collections::BTreeSet;

/// Number of features in [`FEATURE_NAMES`].
pub const FEATURE_COUNT: usize = 8;

/// Maximum number of frame bytes inspected for features.
pub const MAX_SAMPLE_BYTES: usize = 2048;

/// Number of windows sampled from a frame larger than [`MAX_SAMPLE_BYTES`].
pub const SAMPLE_WINDOWS: usize = 4;

/// Stable feature names recorded in the model artifact.
pub const FEATURE_NAMES: [&str; FEATURE_COUNT] = [
    "log2_frame_len",
    "zero_fraction",
    "printable_ascii_fraction",
    "high_byte_fraction",
    "byte_entropy_norm",
    "distinct_byte_fraction",
    "adjacent_equal_fraction",
    "repeated_4byte_fraction",
];

/// A bounded feature vector for one canonical transaction frame.
pub type FeatureVector = [f32; FEATURE_COUNT];

/// Extract bounded features from `plain`.
///
/// The result is always finite. Every value lies in `0.0..=1.0`.
pub fn extract(plain: &[u8]) -> FeatureVector {
    let mut stats = SampleStats::default();
    let len = plain.len();
    let sample_len = len.min(MAX_SAMPLE_BYTES);

    if sample_len > 0 {
        let window_len = if len <= MAX_SAMPLE_BYTES {
            len
        } else {
            MAX_SAMPLE_BYTES / SAMPLE_WINDOWS
        };
        let last = len - window_len;
        let offsets = [0, last / 3, (last * 2) / 3, last];
        for offset in offsets {
            let end = offset.saturating_add(window_len).min(len);
            stats.observe(&plain[offset..end]);
        }
    }

    [
        log_len_norm(len),
        stats.zero_fraction(),
        stats.printable_fraction(),
        stats.high_byte_fraction(),
        stats.entropy_norm(),
        stats.distinct_fraction(),
        stats.adjacent_equal_fraction(),
        stats.repeated_four_byte_fraction(),
    ]
}

fn log_len_norm(len: usize) -> f32 {
    if len == 0 {
        return 0.0;
    }
    let value = (len as f32).log2() / 32.0;
    value.clamp(0.0, 1.0)
}

struct SampleStats {
    total: u64,
    histogram: [u32; 256],
    zero: u64,
    printable: u64,
    high_byte: u64,
    adjacent_equal: u64,
    adjacent_total: u64,
    four_byte_total: u64,
    four_byte_distinct: BTreeSet<u32>,
}

impl Default for SampleStats {
    fn default() -> Self {
        Self {
            total: 0,
            histogram: [0; 256],
            zero: 0,
            printable: 0,
            high_byte: 0,
            adjacent_equal: 0,
            adjacent_total: 0,
            four_byte_total: 0,
            four_byte_distinct: BTreeSet::new(),
        }
    }
}

impl SampleStats {
    fn observe(&mut self, bytes: &[u8]) {
        self.total += bytes.len() as u64;
        let mut previous = None;
        for &byte in bytes {
            self.histogram[byte as usize] += 1;
            if byte == 0 {
                self.zero += 1;
            }
            if byte.is_ascii_graphic() || matches!(byte, b' ' | b'\n' | b'\r' | b'\t') {
                self.printable += 1;
            }
            if byte >= 0x80 {
                self.high_byte += 1;
            }
            if let Some(previous) = previous {
                self.adjacent_total += 1;
                if previous == byte {
                    self.adjacent_equal += 1;
                }
            }
            previous = Some(byte);
        }
        let (chunks, _) = bytes.as_chunks::<4>();
        for chunk in chunks {
            self.four_byte_total += 1;
            self.four_byte_distinct.insert(u32::from_le_bytes(*chunk));
        }
    }

    fn zero_fraction(&self) -> f32 {
        fraction(self.zero, self.total)
    }

    fn printable_fraction(&self) -> f32 {
        fraction(self.printable, self.total)
    }

    fn high_byte_fraction(&self) -> f32 {
        fraction(self.high_byte, self.total)
    }

    fn entropy_norm(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        let total = self.total as f64;
        let mut entropy = 0.0f64;
        for &count in &self.histogram {
            if count > 0 {
                let p = count as f64 / total;
                entropy -= p * p.log2();
            }
        }
        ((entropy / 8.0) as f32).clamp(0.0, 1.0)
    }

    fn distinct_fraction(&self) -> f32 {
        let distinct = self.histogram.iter().filter(|&&count| count > 0).count();
        distinct as f32 / 256.0
    }

    fn adjacent_equal_fraction(&self) -> f32 {
        fraction(self.adjacent_equal, self.adjacent_total)
    }

    fn repeated_four_byte_fraction(&self) -> f32 {
        if self.four_byte_total == 0 {
            return 0.0;
        }
        let repeated = self
            .four_byte_total
            .saturating_sub(self.four_byte_distinct.len() as u64);
        fraction(repeated, self.four_byte_total)
    }
}

fn fraction(part: u64, total: u64) -> f32 {
    if total == 0 {
        return 0.0;
    }
    (part as f64 / total as f64) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_frame_features_are_finite() {
        let features = extract(&[]);
        assert!(features.iter().all(|value| value.is_finite()));
        assert!(features.iter().all(|value| (0.0..=1.0).contains(value)));
    }

    #[test]
    fn extraction_is_bounded_for_large_frames() {
        let mut frame = vec![0u8; 4 * 1024 * 1024];
        frame[0] = 1;
        if let Some(last) = frame.last_mut() {
            *last = 2;
        }
        let features = extract(&frame);
        assert!(features.iter().all(|value| value.is_finite()));
        assert!(features.iter().all(|value| (0.0..=1.0).contains(value)));
    }

    #[test]
    fn repeated_bytes_score_higher_than_uniform_bytes() {
        let repeated = vec![0x41; 4096];
        let mut uniform = Vec::with_capacity(4096);
        for value in 0..4096u32 {
            uniform.push((value % 251) as u8);
        }
        let repeated_features = extract(&repeated);
        let uniform_features = extract(&uniform);
        assert!(
            repeated_features[7] > uniform_features[7],
            "repeated 4-byte fraction should separate repeated data"
        );
        assert!(
            repeated_features[4] < uniform_features[4],
            "entropy should be lower for repeated data"
        );
    }

    #[test]
    fn samples_cover_the_tail_of_large_frames() {
        let mut low = vec![b'a'; 64 * 1024];
        let mut high = low.clone();
        if let Some(last) = high.last_mut() {
            *last = 0;
        }
        if let Some(last) = low.last_mut() {
            *last = b'a';
        }
        let low_features = extract(&low);
        let high_features = extract(&high);
        assert_ne!(
            low_features, high_features,
            "a change in the sampled tail must affect features"
        );
    }
}
