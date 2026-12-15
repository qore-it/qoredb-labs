//! Exact byte charges: the shared page uses the just-verified donor, while a
//! separate verify then repair reads the donor a second time.
use super::fixture::{self, Damage};
use super::recover::complete;
use super::{Fixture, Result, Run, ensure};
use crate::check_store::tier as evidence;
use crate::check_store::tier_mirror::Repair;
use qoredb_goals::canonical::sha256_hex;
use std::path::Path;

pub(super) struct Charges {
    pub created: u64,
    pub repaired_mirror: u64,
    pub written: u64,
    pub shared_missing: u64,
    pub shared_corrupt: u64,
    pub shared: u64,
    pub separate: u64,
    pub saved: u64,
}

/// A prepared damaged copy and the charge one shared page must report.
struct Copy {
    root: String,
    dir: String,
    mirror: String,
    charge: fixture::Charge,
}

fn setup(run: &mut Run<'_>, f: &Fixture, name: &str, missing: bool) -> Result<Copy> {
    let (root, dir, mirror) = fixture::fresh(run, f, name)?;
    complete(run, &root, &dir, &mirror, f, &format!("{name}-seed.log"))?;
    let names = fixture::object_names(f);
    let mut damage = Damage::healthy(evidence::SEALED_RANGES as usize);
    for index in [0usize, 1] {
        if missing {
            fixture::remove(&mirror, &names[index])?;
            damage.mirror_present[index] = false;
        } else {
            fixture::corrupt(&mirror, &names[index])?;
        }
        damage.mirror_valid[index] = false;
    }
    Ok(Copy {
        root,
        dir,
        mirror,
        charge: damage.total(&fixture::sizes(f)),
    })
}

fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The separate verify then repair path: both copies, one donor re-read, the
/// write and one read-back. Returns the bytes it read and wrote.
fn separate(f: &Fixture, copy: &Copy) -> Result<(u64, u64)> {
    let names = fixture::object_names(f);
    let mut reads = 0u64;
    let mut writes = 0u64;
    for name in &names {
        let digest = name.strip_suffix(".qpk").unwrap_or(name);
        let primary = read(&Path::new(&copy.dir).join(name))?;
        let mirror = read(&Path::new(&copy.mirror).join(name))?;
        reads += primary.as_ref().map_or(0, |bytes| bytes.len() as u64);
        reads += mirror.as_ref().map_or(0, |bytes| bytes.len() as u64);
        let primary_ok = primary
            .as_ref()
            .is_some_and(|bytes| sha256_hex(bytes) == digest);
        let mirror_ok = mirror
            .as_ref()
            .is_some_and(|bytes| sha256_hex(bytes) == digest);
        let (source, target) = if primary_ok && !mirror_ok {
            (&copy.dir, &copy.mirror)
        } else if mirror_ok && !primary_ok {
            (&copy.mirror, &copy.dir)
        } else {
            ensure(primary_ok, "the separate path lost every copy")?;
            continue;
        };
        drop((primary, mirror));
        let bytes = std::fs::read(Path::new(source).join(name))?;
        ensure(
            sha256_hex(&bytes) == digest,
            "the separate repair donor changed",
        )?;
        reads += bytes.len() as u64;
        let path = Path::new(target).join(name);
        std::fs::write(&path, &bytes)?;
        writes += bytes.len() as u64;
        let back = std::fs::read(&path)?;
        reads += back.len() as u64;
        ensure(
            sha256_hex(&back) == digest,
            "the separate path read back different bytes",
        )?;
    }
    Ok((reads, writes))
}

fn shared(run: &mut Run<'_>, f: &Fixture, copy: &Copy) -> Result<u64> {
    let value = run.cmd(vec![
        "repair-tier".into(),
        copy.root.clone(),
        "--tier-dir".into(),
        copy.dir.clone(),
        "--mirror-dir".into(),
        copy.mirror.clone(),
        "--ranges".into(),
        "256".into(),
    ])?;
    let repair = Repair::parse(value.0)?;
    fixture::check_page(f, &repair)?;
    let reads = repair
        .primary_read_bytes
        .checked_add(repair.mirror_read_bytes)
        .ok_or_else(|| super::invalid("the shared read charge overflowed"))?;
    ensure(
        repair.after == 0
            && repair.next.is_none()
            && repair.through == evidence::SEALED
            && repair.checked_ranges == evidence::SEALED_RANGES
            && repair.created == copy.charge.created
            && repair.repaired_primary == copy.charge.repaired_primary
            && repair.repaired_mirror == copy.charge.repaired_mirror
            && repair.written_bytes == copy.charge.written_bytes
            && repair.primary_read_bytes == copy.charge.primary_read_bytes
            && repair.mirror_read_bytes == copy.charge.mirror_read_bytes,
        "the shared page did not charge its exact reads and writes",
    )?;
    ensure(
        fixture::matches(f, &copy.dir)? && fixture::matches(f, &copy.mirror)?,
        "shared repair left damaged objects",
    )?;
    Ok(reads)
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Charges> {
    let missing = setup(run, f, "mirror-charge-missing", true)?;
    let shared_missing = shared(run, f, &missing)?;
    let separate_missing = setup(run, f, "mirror-charge-missing-copy", true)?;
    let (separate_missing, written_missing) = separate(f, &separate_missing)?;

    let corrupt = setup(run, f, "mirror-charge-corrupt", false)?;
    let shared_corrupt = shared(run, f, &corrupt)?;
    let separate_corrupt = setup(run, f, "mirror-charge-corrupt-copy", false)?;
    let (separate_corrupt, written_corrupt) = separate(f, &separate_corrupt)?;

    let written = missing.charge.written_bytes + corrupt.charge.written_bytes;
    let created = missing.charge.created + corrupt.charge.created;
    let repaired = missing.charge.repaired_mirror + corrupt.charge.repaired_mirror;
    let shared = shared_missing + shared_corrupt;
    let split = separate_missing + separate_corrupt;
    let saved = split
        .checked_sub(shared)
        .ok_or_else(|| super::invalid("the separate path read less than the shared page"))?;
    ensure(
        created == 2
            && repaired == 2
            && written == written_missing + written_corrupt
            && written == fixture::first_two(f) * 2
            && saved == written
            && shared_missing == fixture::external_bytes(f) * 2
            && shared_corrupt == fixture::external_bytes(f) * 2 + fixture::first_two(f),
        "the shared page did not save exactly one donor read per repair",
    )?;
    Ok(Charges {
        created,
        repaired_mirror: repaired,
        written,
        shared_missing,
        shared_corrupt,
        shared,
        separate: split,
        saved,
    })
}
