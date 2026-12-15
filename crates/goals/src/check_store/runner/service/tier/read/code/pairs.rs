//! Correlated group loss: any two surviving groups must answer every routed
//! object from exactly one verified pair; fewer than two must fail closed.
use super::health::Health;
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_code};

pub(super) struct Loss {
    pub cases: u64,
    pub probes: u64,
    pub reads: u64,
    pub pairs: u64,
    pub missing: u64,
    pub bytes: u64,
    pub survivors: [u8; 6],
    pub refused_cases: u64,
}

fn remove_role(f: &Fixture, dir: &str, role: u8) -> Result<()> {
    for name in fixture::names(f) {
        let digest = fixture::digest(&name)?;
        let path = fixture::slot_path(dir, tier_code::role_slot(&digest, role))
            .join(fixture::shard(&name)?);
        std::fs::remove_file(path)?;
    }
    Ok(())
}

/// The two surviving shards of one object must reconstruct it on their own.
fn reconstruct(f: &Fixture, dir: &str, index: usize, roles: [u8; 2]) -> Result<()> {
    let name = fixture::names(f)[index].clone();
    let digest = fixture::digest(&name)?;
    let shard = fixture::shard(&name)?;
    let read = |role: u8| {
        std::fs::read(fixture::slot_path(dir, tier_code::role_slot(&digest, role)).join(&shard))
    };
    let (low, high) = (roles[0], roles[1]);
    let (a, b) = (read(low)?, read(high)?);
    let (even, odd) = tier_code::pair(low, &a, high, &b)
        .ok_or_else(|| super::invalid("two coded groups did not form a pair"))?;
    let legacy = std::fs::read(std::path::Path::new(&f.dir).join(&name))?;
    let rebuilt: Vec<u8> = even
        .iter()
        .zip(&odd)
        .flat_map(|(even, odd)| [*even, *odd])
        .take(legacy.len())
        .collect();
    let (lo, hi) = tier_code::span(0, legacy.len() as u64)
        .ok_or_else(|| super::invalid("an empty object has no coded span"))?;
    ensure(
        rebuilt == legacy
            && hi - lo == tier_code::piece(legacy.len() as u64)
            && a.len() as u64 == hi - lo
            && b.len() as u64 == hi - lo,
        "the two surviving coded groups did not reconstruct the object",
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, live: &Health) -> Result<Loss> {
    let objects = evidence::SEALED_RANGES;
    let h: u64 = fixture::shard_bytes(f).iter().sum();
    let mut survivors = [0u8; 6];
    let (mut probes, mut reads, mut pairs, mut missing, mut bytes) = (0, 0, 0, 0, 0);
    let mut index = 0;
    for low in 0..tier_code::ROLES {
        for high in low + 1..tier_code::ROLES {
            let label = format!("code-pair-{low}-{high}");
            let (root, dir) = fixture::fresh(run, &live.root, &live.dir, &label)?;
            remove_role(f, &dir, low)?;
            remove_role(f, &dir, high)?;
            let server = fixture::host(run, &root, f, &dir, &format!("{label}.log"))?;
            let mut peer = server.connect()?;
            let idle = fixture::status(&mut peer, f.store)?;
            ensure(
                idle.shard_reads == 0 && idle.verified_reads == 0 && idle.missing == 0,
                "coded counters were not reset on bind",
            )?;
            let surviving: Vec<u8> = (0..tier_code::ROLES)
                .filter(|role| *role != low && *role != high)
                .collect();
            for object in 0..objects as usize {
                fixture::read_object(&mut peer, f, object)?;
                reconstruct(f, &dir, object, [surviving[0], surviving[1]])?;
            }
            let observed = fixture::status(&mut peer, f.store)?;
            let absent = tier_code::consulted(low, high)
                .ok_or_else(|| super::invalid("two deleted groups are not distinct"))?;
            ensure(
                observed.verified_reads == objects
                    && observed.shard_reads == 2 * objects
                    && observed.pair_checks == objects
                    && observed.pair_rejections == 0
                    && observed.missing == absent * objects
                    && observed.invalid_lengths == 0
                    && observed.read_bytes == 2 * h,
                "two surviving groups did not answer every object from two pieces",
            )?;
            survivors[index] = !(1u8 << low) & !(1u8 << high) & 0x0f;
            index += 1;
            probes += objects;
            reads += observed.shard_reads;
            pairs += observed.pair_checks;
            missing += observed.missing;
            bytes += observed.read_bytes;
            server.finish(run)?;
        }
    }

    // One surviving group cannot verify: the read must fail closed.
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-pair-single")?;
    for role in [1u8, 2, 3] {
        remove_role(f, &dir, role)?;
    }
    run.refused(
        vec![
            "point".into(),
            root.clone(),
            fixture::entity(evidence::FIRST),
            format!("--at={}", evidence::FIRST),
            "--tier-code".into(),
            dir,
        ],
        "no verified coded pair",
    )?;

    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-pair-empty")?;
    for role in 0..tier_code::ROLES {
        remove_role(f, &dir, role)?;
    }
    run.refused(
        vec![
            "point".into(),
            root,
            fixture::entity(evidence::FIRST),
            format!("--at={}", evidence::FIRST),
            "--tier-code".into(),
            dir,
        ],
        "no verified coded pair",
    )?;
    Ok(Loss {
        cases: index as u64,
        probes,
        reads,
        pairs,
        missing,
        bytes,
        survivors,
        refused_cases: 2,
    })
}
