//! Independent byte facts, private directories and status waits for the
//! second-copy protection checks.
use super::{Fixture, MirrorOptions, Peer, Result, Run, ensure, invalid};
use crate::bench_server::protocol::Tier;
use crate::check_store::{process::sha256_file, tier as evidence, tier_mirror};
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) const MIRROR_MS: u64 = tier_mirror::MIRROR_MS;
pub(super) const REPEAT_MS: u64 = tier_mirror::REPEAT_MS;
const WAIT: Duration = Duration::from_secs(20);

pub(super) fn policy(interval_ms: u64) -> Tier {
    Tier {
        interval_ms,
        paused: false,
    }
}

pub(super) fn paused() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

pub(super) fn options(interval_ms: Option<u64>, max_bytes: Option<u64>) -> MirrorOptions {
    MirrorOptions {
        interval_ms,
        max_bytes,
    }
}

pub(super) fn no_cap(interval_ms: u64) -> MirrorOptions {
    options(Some(interval_ms), None)
}

pub(super) fn directory(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    crate::check_store::runner::support::path_string(&path)
}

/// A private routed store, its external directory and an empty mirror.
pub(super) fn fresh(run: &Run<'_>, f: &Fixture, name: &str) -> Result<(String, String, String)> {
    let (root, dir) = super::super::fixture::fresh(run, &f.root, &f.dir, name)?;
    let mirror = directory(run, &format!("{name}-mirror"))?;
    Ok((root, dir, mirror))
}

/// Poll until the durable frame proofs cover the whole external prefix.
pub(super) fn wait_frame(
    peer: &mut Peer,
    store: [u8; 16],
) -> Result<crate::check_store::tier_read::Status> {
    let end = Instant::now() + WAIT;
    let mut last = 0;
    loop {
        let reads = super::super::status::Status::read(peer)?;
        reads.bound(store, crate::bench_server::protocol::TIER_READ_FRAME)?;
        ensure(reads.through >= last, "the frame proof prefix rewound")?;
        last = reads.through;
        if reads.through == evidence::SEALED
            && reads.ranges == evidence::SEALED_RANGES
            && !reads.pending
        {
            return Ok(reads);
        }
        ensure(
            Instant::now() < end,
            "durable frame proofs did not cover the routed prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Whole immutable object bytes, one per externally routed range.
pub(super) fn sizes(f: &Fixture) -> Vec<u64> {
    f.inventory
        .objects
        .iter()
        .map(|(_, through)| f.inventory.sizes[(through - 1) as usize].1)
        .collect()
}

pub(super) fn size(f: &Fixture, index: usize) -> u64 {
    sizes(f)[index]
}

pub(super) fn first_two(f: &Fixture) -> u64 {
    sizes(f)[..2].iter().sum()
}

pub(super) fn object_names(f: &Fixture) -> Vec<String> {
    f.inventory
        .objects
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

/// One checked file: length, inode, modification time and content digest.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Mark {
    len: u64,
    ino: u64,
    mtime: (i64, i64),
    digest: String,
}

pub(super) fn inventory(dir: &str) -> Result<BTreeMap<String, Mark>> {
    let mut marks = BTreeMap::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let meta = entry.path().symlink_metadata()?;
        ensure(
            meta.is_file() && meta.nlink() == 1 && meta.len() <= 9 * 1024 * 1024,
            "a protection directory holds a non-file entry",
        )?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| invalid("protection file name is not UTF-8"))?;
        let (digest, len) = sha256_file(&entry.path())?;
        ensure(
            len == meta.len() && len > 0,
            "a protection file changed while it was hashed",
        )?;
        marks.insert(
            name,
            Mark {
                len,
                ino: meta.ino(),
                mtime: (meta.mtime(), meta.mtime_nsec()),
                digest,
            },
        );
    }
    ensure(
        marks.len() <= 4,
        "a protection directory holds too many files",
    )?;
    Ok(marks)
}

/// Same names, lengths and digests. `false` also covers an added or lost file.
pub(super) fn same(a: &BTreeMap<String, Mark>, b: &BTreeMap<String, Mark>) -> bool {
    a.len() == b.len()
        && a.iter().all(|(name, left)| {
            b.get(name)
                .is_some_and(|right| left.len == right.len && left.digest == right.digest)
        })
}

/// Same names, lengths, digests and physical identities: no rewrite happened.
pub(super) fn untouched(a: &BTreeMap<String, Mark>, b: &BTreeMap<String, Mark>) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(name, left)| b.get(name).is_some_and(|right| left == right))
}

pub(super) fn remove(dir: &str, name: &str) -> Result<()> {
    std::fs::remove_file(Path::new(dir).join(name))?;
    Ok(())
}

pub(super) fn corrupt(dir: &str, name: &str) -> Result<()> {
    super::super::super::files::corrupt(&Path::new(dir).join(name))
}

pub(super) fn remove_all(f: &Fixture, dir: &str) -> Result<u64> {
    let names = object_names(f);
    for name in &names {
        remove(dir, name)?;
    }
    Ok(names.len() as u64)
}

/// Cut a file to half its length: present but not a readable object.
pub(super) fn truncate_half(dir: &str, name: &str) -> Result<()> {
    let path = Path::new(dir).join(name);
    let bytes = std::fs::read(&path)?;
    ensure(!bytes.is_empty(), "cannot truncate an empty file")?;
    std::fs::write(&path, &bytes[..bytes.len() / 2])?;
    Ok(())
}

pub(super) fn status(peer: &mut Peer, store: [u8; 16]) -> Result<tier_mirror::Status> {
    let status = tier_mirror::Status::parse(peer.tier_mirror()?)?;
    status.bound(store)?;
    Ok(status)
}

/// Poll for the first completed sweep of the whole external prefix.
pub(super) fn wait_complete(
    peer: &mut Peer,
    store: [u8; 16],
    through: u64,
) -> Result<tier_mirror::Status> {
    let end = Instant::now() + WAIT;
    let mut last = 0;
    loop {
        let s = status(peer, store)?;
        ensure(s.through >= last, "the protected prefix rewound")?;
        ensure(s.through <= through, "the protected prefix jumped ahead")?;
        last = s.through;
        if s.through == through
            && s.passes >= 1
            && !s.pending
            && s.passes.checked_mul(evidence::SEALED_RANGES) == Some(s.checked_ranges)
        {
            return Ok(s);
        }
        ensure(
            Instant::now() < end,
            "no complete protection sweep reached the external prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll for the first published protected range of a capped bind.
pub(super) fn wait_first(peer: &mut Peer, store: [u8; 16]) -> Result<tier_mirror::Status> {
    let end = Instant::now() + WAIT;
    loop {
        let s = status(peer, store)?;
        if s.checked_ranges >= 1 && s.through > 0 {
            return Ok(s);
        }
        ensure(Instant::now() < end, "a capped bind protected no range")?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll until the prefix cap is reported as the limiting condition.
pub(super) fn wait_limited(peer: &mut Peer, store: [u8; 16]) -> Result<tier_mirror::Status> {
    let end = Instant::now() + WAIT;
    loop {
        let s = status(peer, store)?;
        if s.limited {
            return Ok(s);
        }
        ensure(Instant::now() < end, "the prefix cap was not reported")?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Poll until at least `checked` ranges were verified in this bind.
pub(super) fn wait_checked(
    peer: &mut Peer,
    store: [u8; 16],
    checked: u64,
) -> Result<tier_mirror::Status> {
    let end = Instant::now() + WAIT;
    loop {
        let s = status(peer, store)?;
        if s.checked_ranges >= checked {
            return Ok(s);
        }
        ensure(Instant::now() < end, "a repeat sweep was not observed")?;
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Poll until at least `passes` complete sweeps were counted.
pub(super) fn wait_passes(
    peer: &mut Peer,
    store: [u8; 16],
    passes: u64,
) -> Result<tier_mirror::Status> {
    let end = Instant::now() + WAIT;
    loop {
        let s = status(peer, store)?;
        if s.passes >= passes
            && s.passes.checked_mul(evidence::SEALED_RANGES) == Some(s.checked_ranges)
        {
            return Ok(s);
        }
        ensure(
            Instant::now() < end,
            "no repeat protection sweep was observed",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Expected reads and writes of one complete sweep over both copies.
pub(super) struct Charge {
    pub created: u64,
    pub repaired_primary: u64,
    pub repaired_mirror: u64,
    pub written_bytes: u64,
    pub primary_read_bytes: u64,
    pub mirror_read_bytes: u64,
}

pub(super) struct Damage {
    pub primary_present: Vec<bool>,
    pub primary_valid: Vec<bool>,
    pub primary_readable: Vec<bool>,
    pub mirror_present: Vec<bool>,
    pub mirror_valid: Vec<bool>,
    pub mirror_readable: Vec<bool>,
}

impl Damage {
    pub(super) fn healthy(count: usize) -> Self {
        Self {
            primary_present: vec![true; count],
            primary_valid: vec![true; count],
            primary_readable: vec![true; count],
            mirror_present: vec![true; count],
            mirror_valid: vec![true; count],
            mirror_readable: vec![true; count],
        }
    }

    pub(super) fn total(&self, sizes: &[u64]) -> Charge {
        let mut charge = Charge {
            created: 0,
            repaired_primary: 0,
            repaired_mirror: 0,
            written_bytes: 0,
            primary_read_bytes: 0,
            mirror_read_bytes: 0,
        };
        for (index, size) in sizes.iter().enumerate() {
            let primary = self.primary_present[index];
            let mirror = self.mirror_present[index];
            let primary_ok = primary && self.primary_valid[index];
            let mirror_ok = mirror && self.mirror_valid[index];
            if primary && self.primary_readable[index] {
                charge.primary_read_bytes += size;
            }
            if mirror && self.mirror_readable[index] {
                charge.mirror_read_bytes += size;
            }
            match (primary_ok, mirror_ok) {
                (true, true) => {}
                (false, true) => {
                    charge.repaired_primary += 1;
                    charge.primary_read_bytes += size;
                    charge.written_bytes += size;
                }
                (true, false) => {
                    if mirror {
                        charge.repaired_mirror += 1;
                    } else {
                        charge.created += 1;
                    }
                    charge.mirror_read_bytes += size;
                    charge.written_bytes += size;
                }
                (false, false) => {}
            }
        }
        charge
    }
}

pub(super) fn external_bytes(f: &Fixture) -> u64 {
    f.inventory.object_bytes
}

pub(super) fn check_page(f: &Fixture, r: &tier_mirror::Repair) -> Result<()> {
    ensure(
        r.store_id == f.store
            && r.head == evidence::SEALED
            && r.external_ranges == f.inventory.ranges
            && r.external_through == f.inventory.transactions
            && r.external_bytes == f.inventory.object_bytes,
        "repair page changed store or external inventory",
    )
}

pub(super) fn matches(f: &Fixture, mirror: &str) -> Result<bool> {
    Ok(same(&inventory(&f.dir)?, &inventory(mirror)?))
}
