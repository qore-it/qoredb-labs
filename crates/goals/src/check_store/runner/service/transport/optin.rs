//! The opt-in launch bindings: sealed-frame packing and verified proof reads.
use super::*;

impl Host {
    /// A compact binding that packs sealed frames. `dir` selects the external
    /// route (`dir`) or the single local file (`local`); `read` optionally
    /// selects a verified frame-proof read mode for that directory.
    pub(in crate::check_store::runner::service) fn packing(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        host: PackingHost<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(run, root, 1, log, id, host.bindings())
    }

    /// A verified proof-read binding that can share one record across both
    /// dependent frames of one lookup.
    pub(in crate::check_store::runner::service) fn proofs(
        run: &Run<'_>,
        root: &str,
        id: [u8; 16],
        host: ProofHost<'_>,
        log: &str,
    ) -> Result<Self> {
        Self::launch(run, root, 1, log, id, host.bindings())
    }
}
