//! Shared authenticated proof lookups for dependent temporal points.
//!
//! A sealed range holds one verified proof record covering all of its frames,
//! and a dependent point resolves its own frame plus one earlier anchor in that
//! same range. A single lookup may pay that record once and share it with the
//! anchor, while a later request pays again. This module owns the public
//! accounting: exact proof and physical-read charges, hot and whole controls,
//! concurrent clients, width changes, coded growth and a degraded rebind.
use super::*;
use qoredb::service::TierProofStatus;

#[path = "proofs/auto.rs"]
mod auto;
#[path = "proofs/coded.rs"]
mod coded;
#[path = "proofs/concurrent.rs"]
mod concurrent;
#[path = "proofs/frame.rs"]
mod frame;
#[path = "proofs/widths.rs"]
mod widths;

/// The planned dependent middle version and the anchor it references.
pub(crate) const CHILD: VersionId = VersionId {
    transaction: 2,
    ordinal: 0,
};
pub(crate) const ANCHOR: VersionId = VersionId {
    transaction: 1,
    ordinal: 0,
};

/// Encoded proof record of one sealed range, including its 76-byte locator.
pub(crate) fn proof(width: u64) -> u64 {
    116 + 36 * width
}

/// The proof counters as (lookups, bytes) pairs, one pair per counter class.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Counts {
    pub(crate) catalog: (u64, u64),
    pub(crate) cache: (u64, u64),
    pub(crate) frames: (u64, u64),
    pub(crate) anchors: (u64, u64),
    pub(crate) reuses: (u64, u64),
}

impl Counts {
    pub(crate) fn of(s: &TierProofStatus) -> Self {
        Self {
            catalog: (s.catalog_lookups, s.catalog_bytes),
            cache: (s.cache_lookups, s.cache_bytes),
            frames: (s.frame_reads, s.frame_bytes),
            anchors: (s.anchor_reads, s.anchor_bytes),
            reuses: (s.reuses, s.reused_bytes),
        }
    }

    pub(crate) fn since(self, b: Self) -> Self {
        let pair = |a: (u64, u64), b: (u64, u64)| (a.0 - b.0, a.1 - b.1);
        Self {
            catalog: pair(self.catalog, b.catalog),
            cache: pair(self.cache, b.cache),
            frames: pair(self.frames, b.frames),
            anchors: pair(self.anchors, b.anchors),
            reuses: pair(self.reuses, b.reuses),
        }
    }

    pub(crate) fn scale(self, n: u64) -> Self {
        let pair = |a: (u64, u64)| (a.0 * n, a.1 * n);
        Self {
            catalog: pair(self.catalog),
            cache: pair(self.cache),
            frames: pair(self.frames),
            anchors: pair(self.anchors),
            reuses: pair(self.reuses),
        }
    }
}

/// One point read with the proof counters and physical reads it added.
pub(crate) struct Charge {
    pub(crate) proofs: Counts,
    pub(crate) frames: (u64, u64),
    pub(crate) whole: (u64, u64),
    pub(crate) objects: u64,
}

pub(crate) fn charge(c: &mut Client, cut: &BranchCut, id: VersionId) -> Charge {
    let before = Counts::of(&c.tier_proofs().unwrap());
    let r = c.tier_reads().unwrap();
    let objects = c.tier().unwrap().object_reads;
    let hit = point(c, cut, KEY, Selector::Exact(id)).expect("sealed version");
    assert_eq!(hit.version.id, id);
    let a = c.tier_reads().unwrap();
    let frames = (a.frame_reads - r.frame_reads, a.frame_bytes - r.frame_bytes);
    let whole = (a.whole_reads - r.whole_reads, a.whole_bytes - r.whole_bytes);
    let objects = c.tier().unwrap().object_reads - objects;
    assert_eq!(
        objects,
        frames.0 + whole.0,
        "object reads are whole and frame"
    );
    let proofs = Counts::of(&c.tier_proofs().unwrap());
    assert_eq!(proofs.frames.0, before.frames.0 + frames.0, "same frames");
    assert_eq!(proofs.frames.1, before.frames.1 + frames.1, "same bytes");
    Charge {
        proofs: proofs.since(before),
        frames,
        whole,
        objects,
    }
}

/// A dependent lookup pays one proof, its own frame and one anchor frame.
pub(crate) fn dependent(c: &mut Client, cut: &BranchCut, width: u64) -> u64 {
    let look = charge(c, cut, CHILD);
    let p = look.proofs;
    let record = proof(width);
    assert_eq!(p.catalog, (1, record), "one range proof for the lookup");
    assert_eq!(p.cache, (0, 0));
    assert_eq!(
        p.reuses,
        (1, record),
        "the anchor shares what the child paid"
    );
    assert_eq!(p.frames.0, p.catalog.0 + p.cache.0 + p.reuses.0);
    assert_eq!(p.frames.0, 2, "child and anchor are two verified frames");
    assert_eq!(p.anchors.0, 1);
    assert!(p.anchors.1 > 0 && p.anchors.1 < p.frames.1);
    assert_eq!(
        look.frames, p.frames,
        "physical tier reads match the charge"
    );
    assert_eq!((look.whole, look.objects), ((0, 0), 2));
    p.frames.1 - p.anchors.1
}

/// An independent lookup pays the same proof and fetches one frame.
pub(crate) fn independent(c: &mut Client, cut: &BranchCut, width: u64) -> u64 {
    let look = charge(c, cut, ANCHOR);
    let p = look.proofs;
    assert_eq!(p.catalog, (1, proof(width)));
    assert_eq!((p.cache, p.anchors, p.reuses), ((0, 0), (0, 0), (0, 0)));
    assert_eq!(p.frames, (1, look.frames.1));
    assert_eq!(p.frames.0, p.catalog.0 + p.cache.0 + p.reuses.0);
    assert_eq!(
        (look.frames, look.whole, look.objects),
        (p.frames, (0, 0), 1)
    );
    p.frames.1
}

/// Read a point without charge assertions; concurrent readers interleave them.
pub(crate) fn read(c: &mut Client, cut: &BranchCut, key: &str, selector: Selector) -> String {
    let hit = point(c, cut, key, selector).unwrap_or_else(|| panic!("missing {key}"));
    hit.version.operation.payload().unwrap().to_owned()
}

/// A fresh bind shares proofs and reports no sparse lookup yet.
pub(crate) fn zero(c: &mut Client) -> TierProofStatus {
    let status = c.tier_proofs().unwrap();
    assert!(status.shared, "shared proof lookups must be enabled");
    assert_eq!(
        Counts::of(&status),
        Counts::default(),
        "counters reset on bind"
    );
    status
}
