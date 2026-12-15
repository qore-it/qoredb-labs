//! Corrupt, short and missing pieces: the first group is retried once, every
//! pair is charged in original order, and the verified object is unchanged.
use super::health::Health;
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_code};

pub(super) struct Charges {
    pub reads: u64,
    pub pairs: u64,
    pub rejections: u64,
    pub verified: u64,
    pub bytes: u64,
    pub invalid: u64,
    pub missing: u64,
}

fn path(f: &Fixture, dir: &str, index: usize, role: u8) -> Result<std::path::PathBuf> {
    let name = fixture::names(f)[index].clone();
    let digest = fixture::digest(&name)?;
    Ok(fixture::slot_path(dir, tier_code::role_slot(&digest, role)).join(fixture::shard(&name)?))
}

fn corrupt(f: &Fixture, dir: &str, index: usize, role: u8) -> Result<()> {
    let path = path(f, dir, index, role)?;
    let mut bytes = std::fs::read(&path)?;
    ensure(!bytes.is_empty(), "cannot corrupt an empty coded shard")?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(path, bytes)?;
    Ok(())
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, live: &Health) -> Result<Charges> {
    let shard = fixture::shard_bytes(f);
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-charge")?;
    corrupt(f, &dir, 0, 0)?;
    let short = path(f, &dir, 1, 0)?;
    let bytes = std::fs::read(&short)?;
    ensure(!bytes.is_empty(), "cannot truncate an empty coded shard")?;
    std::fs::write(&short, &bytes[..bytes.len() / 2])?;
    std::fs::remove_file(path(f, &dir, 2, 1)?)?;
    corrupt(f, &dir, 3, 0)?;
    corrupt(f, &dir, 3, 1)?;

    let server = fixture::host(run, &root, f, &dir, "code-charge.log")?;
    let mut peer = server.connect()?;
    let idle = fixture::status(&mut peer, f.store)?;
    ensure(
        idle.shard_reads == 0
            && idle.pair_checks == 0
            && idle.verified_reads == 0
            && idle.missing == 0
            && idle.invalid_lengths == 0,
        "coded counters were not reset on bind",
    )?;

    // One corrupt first group: three reads, three pairs, two rejections.
    fixture::read_object(&mut peer, f, 0)?;
    let first = fixture::status(&mut peer, f.store)?;
    ensure(
        first.shard_reads == 3
            && first.pair_checks == 3
            && first.pair_rejections == 2
            && first.verified_reads == 1
            && first.missing == 0
            && first.invalid_lengths == 0
            && first.read_bytes == 3 * shard[0],
        "a corrupt first group did not retry the natural order and charge every pair",
    )?;

    // A short last group is counted as an invalid length without read bytes.
    fixture::read_object(&mut peer, f, 1)?;
    let second = fixture::status(&mut peer, f.store)?;
    ensure(
        second.shard_reads == first.shard_reads + 2
            && second.pair_checks == first.pair_checks + 1
            && second.pair_rejections == first.pair_rejections
            && second.verified_reads == first.verified_reads + 1
            && second.invalid_lengths == 1
            && second.missing == 0
            && second.read_bytes == first.read_bytes + 2 * shard[1],
        "a short coded shard was read or charged as a piece",
    )?;

    // A missing group is skipped and the next one is paired with the first.
    fixture::read_object(&mut peer, f, 2)?;
    let third = fixture::status(&mut peer, f.store)?;
    ensure(
        third.shard_reads == second.shard_reads + 2
            && third.pair_checks == second.pair_checks + 1
            && third.pair_rejections == second.pair_rejections
            && third.verified_reads == second.verified_reads + 1
            && third.missing == 1
            && third.invalid_lengths == 1
            && third.read_bytes == second.read_bytes + 2 * shard[2],
        "a missing coded group was read or answered without a verified pair",
    )?;

    // Two corrupt groups: four reads and all six pairs, five of them rejected.
    fixture::read_object(&mut peer, f, 3)?;
    let total = fixture::status(&mut peer, f.store)?;
    ensure(
        total.shard_reads == third.shard_reads + 4
            && total.pair_checks == third.pair_checks + 6
            && total.pair_rejections == third.pair_rejections + 5
            && total.verified_reads == third.verified_reads + 1
            && total.missing == 1
            && total.invalid_lengths == 1
            && total.read_bytes == third.read_bytes + 4 * shard[3],
        "two corrupt groups did not try the last pair in original order",
    )?;
    ensure(
        total.shard_reads == 11
            && total.pair_checks == 11
            && total.pair_rejections == 7
            && total.verified_reads == u64::from(tier_code::ROLES)
            && total.read_bytes == 3 * shard[0] + 2 * shard[1] + 2 * shard[2] + 4 * shard[3],
        "the four measured coded fetches were not charged exactly",
    )?;
    ensure(
        total.external_through == evidence::SEALED
            && total.external_bytes == f.inventory.object_bytes,
        "the coded charges changed the external prefix",
    )?;
    server.finish(run)?;
    Ok(Charges {
        reads: total.shard_reads,
        pairs: total.pair_checks,
        rejections: total.pair_rejections,
        verified: total.verified_reads,
        bytes: total.read_bytes,
        invalid: total.invalid_lengths,
        missing: total.missing,
    })
}
