//! The startup bindings one `Host` launch collects before it starts a child.
use crate::bench_server::protocol::{Maintenance, MirrorOptions, Partition, Tier};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(in crate::check_store::runner::service) struct Bindings {
    pub(in crate::check_store::runner::service) maintenance: Option<Maintenance>,
    pub(in crate::check_store::runner::service) partition: Option<Partition>,
    pub(in crate::check_store::runner::service) tier: Option<(PathBuf, Tier)>,
    pub(in crate::check_store::runner::service) tier_read: Option<String>,
    pub(in crate::check_store::runner::service) tier_cache_bytes: Option<usize>,
    pub(in crate::check_store::runner::service) mirror: Option<(PathBuf, MirrorOptions)>,
    pub(in crate::check_store::runner::service) pool: bool,
    pub(in crate::check_store::runner::service) code: bool,
    pub(in crate::check_store::runner::service) compact: bool,
    /// The packing route: an external directory, or `None` for the local copy.
    pub(in crate::check_store::runner::service) packing: Option<(Option<PathBuf>, String)>,
    /// The optional sealing representation and whether proofs are shared.
    pub(in crate::check_store::runner::service) proofs: Option<(Option<String>, bool)>,
    /// An explicit coded placement policy; `None` keeps the stored or default one.
    pub(in crate::check_store::runner::service) placement: Option<String>,
    /// The automatic coded-scrub interval, when requested.
    pub(in crate::check_store::runner::service) scrub: Option<u64>,
    /// Grouped extents: the optional width, optional policy, interval and the
    /// bounded batch and lanes of the automatic scrub.
    pub(in crate::check_store::runner::service) extents: Option<ExtentSpec>,
}

/// The grouped extent binding one launch requests.
pub(in crate::check_store::runner::service) struct ExtentSpec {
    pub width: Option<usize>,
    pub mode: Option<String>,
    pub scrub: Option<u64>,
    pub batch: usize,
    pub lanes: usize,
    /// Opt-in copy-on-write replacement of one damaged extent file.
    pub reflink: bool,
}

/// One grouped extent launch: the width, an optional placement policy, the
/// external movement policy and the automatic scrub with its bounded batch and
/// lanes.
pub(in crate::check_store::runner::service) struct ExtentLaunch<'a> {
    pub policy: &'a Tier,
    pub width: Option<usize>,
    pub mode: Option<&'a str>,
    pub scrub: Option<u64>,
    pub batch: usize,
    pub lanes: usize,
    pub reflink: bool,
}

impl ExtentLaunch<'_> {
    pub(in crate::check_store::runner::service) fn spec(&self) -> ExtentSpec {
        ExtentSpec {
            width: self.width,
            mode: self.mode.map(str::to_owned),
            scrub: self.scrub,
            batch: self.batch,
            lanes: self.lanes,
            reflink: self.reflink,
        }
    }

    /// The same bind with the opt-in copy-on-write repair enabled.
    pub(in crate::check_store::runner::service) fn reflinked(mut self) -> Self {
        self.reflink = true;
        self
    }
}

/// One external tier directory, movement policy and verified read mode.
pub(in crate::check_store::runner::service) struct FrameBinding<'a> {
    pub dir: &'a Path,
    pub policy: Tier,
    pub mode: &'a str,
}

impl FrameBinding<'_> {
    pub(in crate::check_store::runner::service) fn bindings(&self) -> Bindings {
        Bindings {
            tier: Some((self.dir.to_path_buf(), self.policy)),
            tier_read: Some(self.mode.to_owned()),
            ..Bindings::default()
        }
    }
}

/// One packing launch: the seal policy, the external directory (or `None` for
/// the single local file), the policy label and an optional frame read mode.
pub(in crate::check_store::runner::service) struct PackingHost<'a> {
    pub seal: &'a Partition,
    pub dir: Option<&'a Path>,
    pub mode: &'a str,
    pub read: Option<&'a str>,
}

impl PackingHost<'_> {
    pub(in crate::check_store::runner::service) fn bindings(&self) -> Bindings {
        Bindings {
            partition: Some(self.seal.clone()),
            tier_read: self.read.map(str::to_owned),
            packing: Some((self.dir.map(Path::to_path_buf), self.mode.to_owned())),
            ..Bindings::default()
        }
    }
}

/// One proof-sharing launch: an external directory and movement policy, the
/// verified read mode, an optional sealing representation and sharing.
pub(in crate::check_store::runner::service) struct ProofHost<'a> {
    pub seal: Option<&'a Partition>,
    pub dir: &'a Path,
    pub policy: Tier,
    pub read: &'a str,
    pub packing: Option<&'a str>,
    pub shared: bool,
}

impl ProofHost<'_> {
    pub(in crate::check_store::runner::service) fn bindings(&self) -> Bindings {
        Bindings {
            partition: self.seal.cloned(),
            tier: Some((self.dir.to_path_buf(), self.policy)),
            tier_read: Some(self.read.to_owned()),
            proofs: Some((self.packing.map(str::to_owned), self.shared)),
            ..Bindings::default()
        }
    }
}
