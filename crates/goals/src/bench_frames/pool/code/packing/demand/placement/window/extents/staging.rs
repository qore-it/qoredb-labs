//! Model block intersections separately from submitted payload.
use super::*;

pub(super) const BLOCK: u64 = 4096;

pub(super) fn block(n: u64) -> u64 {
    n.div_ceil(BLOCK) * BLOCK
}

/// Distinct `block_size` blocks touched by the given `(offset, length)` spans.
pub(super) fn dirty(spans: &[(u64, u64)], block_size: u64) -> Result<u64> {
    ensure(block_size > 0, "block size must be positive")?;
    let mut ends = Vec::with_capacity(spans.len());
    for &(offset, len) in spans {
        ensure(len > 0, "empty damaged span")?;
        let last = offset
            .checked_add(len - 1)
            .ok_or_else(|| GoalError::Invalid("damaged span overflow".into()))?;
        ends.push((offset / block_size, last / block_size));
    }
    ends.sort_unstable();
    let mut total = 0u128;
    let mut open: Option<(u64, u64)> = None;
    for (first, last) in ends {
        match open {
            Some((start, end)) if first <= end.saturating_add(1) => {
                open = Some((start, end.max(last)))
            }
            Some((start, end)) => {
                total += u128::from(end - start) + 1;
                open = Some((first, last));
            }
            None => open = Some((first, last)),
        }
    }
    if let Some((start, end)) = open {
        total += u128::from(end - start) + 1;
    }
    u64::try_from(total * u128::from(block_size))
        .map_err(|_| GoalError::Invalid("block footprint overflow".into()))
}

/// What one staged repair actually submitted for writing.
#[derive(Clone, Copy)]
pub(super) struct Writes {
    /// The individual whole-file control for the same logical piece.
    pub piece_bytes: u64,
    /// The grouped whole-file replacement charged today.
    pub whole_bytes: u64,
    /// Bytes the repair submitted, whole-file when nothing was staged.
    pub staged_bytes: u64,
    /// 4 KiB block-rounded footprint of `staged_bytes` at the damaged offsets.
    pub staged_4k: u64,
    pub path: &'static str,
}

impl Writes {
    /// A clone is only credited when the same file really submitted fewer bytes.
    pub(super) fn credited(&self) -> bool {
        self.path == "clone"
    }

    pub(super) fn reason(&self) -> &'static str {
        match self.path {
            "clone" => "staged clone patched only the damaged pieces; readback stayed whole",
            "no_reduction" => "staged repair submitted no fewer bytes than a whole replacement",
            _ => "no eligible piece or no filesystem clone; the whole file was written",
        }
    }

    pub(super) fn submitted_reduction(&self) -> u64 {
        self.whole_bytes.saturating_sub(self.staged_bytes)
    }

    pub(super) fn blocks_reduction(&self) -> u64 {
        block(self.whole_bytes).saturating_sub(self.staged_4k)
    }

    pub(super) fn row(&self) -> Value {
        json!({"piece_bytes":self.piece_bytes,"whole_bytes":self.whole_bytes,
            "staged_bytes":self.staged_bytes,"whole_4k":block(self.whole_bytes),
            "staged_4k":self.staged_4k,"submitted_reduction_bytes":self.submitted_reduction(),
            "blocks_4k_reduction":self.blocks_reduction(),"path":self.path,
            "credited":self.credited(),"reason":self.reason()})
    }
}

/// Turn an observed staged outcome into a write claim, refusing fictitious credit.
pub(super) fn credit(whole: u64, piece: u64, staged: Option<(u64, u64)>) -> Writes {
    let (bytes, blocks, path) = match staged {
        Some((patched, blocks))
            if patched == piece
                && piece > 0
                && patched < whole
                && (block(patched)..=block(whole)).contains(&blocks)
                && blocks.is_multiple_of(BLOCK) =>
        {
            (patched, blocks, "clone")
        }
        Some(_) => (whole, block(whole), "no_reduction"),
        None => (whole, block(whole), "whole"),
    };
    Writes {
        piece_bytes: piece,
        whole_bytes: whole,
        staged_bytes: bytes,
        staged_4k: blocks,
        path,
    }
}

/// Both inodes coexist until the old descriptor drains.
pub(super) fn coexist(old: u64, whole: u64, marginal_4k: u64) -> Value {
    json!({"retained_old_bytes":old,"new_file_bytes":whole,"modeled_shared_4k":block(whole)-marginal_4k,
        "modeled_marginal_4k":marginal_4k,"declared_peak_4k":block(old)+block(whole),
        "modeled_distinct_4k":block(old)+marginal_4k,
        "attribution":"4 KiB intersections only. Per-file st_blocks may include the same blocks twice; this is not a write cost or a measured device saving."})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_rounding_and_overlapping_spans_charge_distinct_blocks() {
        assert_eq!(block(0), 0);
        assert_eq!(block(1), 4096);
        assert_eq!(block(4096), 4096);
        assert_eq!(block(4097), 8192);
        assert_eq!(dirty(&[(0, 1)], BLOCK).unwrap(), 4096);
        assert_eq!(dirty(&[(4095, 2)], BLOCK).unwrap(), 8192);
        assert_eq!(dirty(&[(1000, 1), (2000, 1)], BLOCK).unwrap(), 4096);
        assert_eq!(dirty(&[(0, 1), (4096, 1)], BLOCK).unwrap(), 8192);
        assert_eq!(dirty(&[(0, 4096), (4096, 4096)], BLOCK).unwrap(), 8192);
        assert!(dirty(&[(u64::MAX, 2)], BLOCK).is_err());
        assert!(dirty(&[(0, u64::MAX)], BLOCK).is_err());
        assert!(dirty(&[(0, u64::MAX), (u64::MAX, 1)], 1).is_err());
        assert!(dirty(&[(0, 0)], BLOCK).is_err());
        assert!(dirty(&[(0, 1)], 0).is_err());
    }

    #[test]
    fn a_stage_that_saves_nothing_earns_no_credit() {
        let whole = 45_597;
        let none = credit(whole, 1_523, None);
        assert!(!none.credited());
        assert_eq!((none.staged_bytes, none.submitted_reduction()), (whole, 0));
        assert_eq!(none.staged_4k, block(whole));

        let same = credit(whole, 1_523, Some((whole, block(whole))));
        assert!(!same.credited());
        assert_eq!(same.path, "no_reduction");
        assert_eq!(same.submitted_reduction(), 0);
        assert!(!credit(whole, 1_523, Some((0, 0))).credited());
        assert!(!credit(whole, 1_523, Some((1_523, 0))).credited());

        let staged = credit(whole, 1_523, Some((1_523, 4096)));
        assert!(staged.credited());
        assert_eq!(staged.submitted_reduction(), 44_074);
        assert_eq!(staged.blocks_reduction(), 45_056);
    }

    #[test]
    fn coexistence_never_converts_shared_extents_into_a_write_saving() {
        let whole = 45_597;
        let staged = credit(whole, 1_523, Some((1_523, 4096)));
        let peak = coexist(whole, whole, staged.staged_4k);
        assert_eq!(peak["modeled_shared_4k"], json!(45_056));
        assert_eq!(peak["modeled_marginal_4k"], json!(4096));
        assert_eq!(peak["modeled_distinct_4k"], json!(53_248));
        assert_eq!(peak["declared_peak_4k"], json!(98_304));
        assert!(
            peak["attribution"]
                .as_str()
                .unwrap()
                .contains("not a write cost")
        );
        assert!(!staged.row()["reason"].as_str().unwrap().contains("device"));
    }
}
