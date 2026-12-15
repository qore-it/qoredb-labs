//! Verifier exhaustion: four corrupt groups leave no verified pair, so the
//! store must fence instead of serving unverified bytes.
use super::health::Health;
use super::{Fixture, Result, Run, ensure, evidence, fixture, tier_code};

pub(super) struct Exhaustion {
    pub refusals: u64,
}

fn corrupt_all(f: &Fixture, dir: &str, index: usize) -> Result<()> {
    let name = fixture::names(f)[index].clone();
    let digest = fixture::digest(&name)?;
    let shard = fixture::shard(&name)?;
    for role in 0..tier_code::ROLES {
        let path = fixture::slot_path(dir, tier_code::role_slot(&digest, role)).join(&shard);
        let mut bytes = std::fs::read(&path)?;
        ensure(!bytes.is_empty(), "cannot corrupt an empty coded shard")?;
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x5a;
        std::fs::write(&path, bytes)?;
    }
    Ok(())
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, live: &Health) -> Result<Exhaustion> {
    let mut refusals = 0;

    // A live binding loses every group of one object after it was verified.
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-exhaust")?;
    let server = fixture::host(run, &root, f, &dir, "code-exhaust.log")?;
    let mut peer = server.connect()?;
    ensure(
        fixture::status(&mut peer, f.store)?.verified_reads == 0,
        "the coded counters were not reset on bind",
    )?;
    corrupt_all(f, &dir, 0)?;
    let probe = fixture::point(f, evidence::FIRST);
    ensure(
        peer.rpc(probe)
            .is_err_and(|error| error.to_string().contains("no verified coded pair")),
        "four corrupt shards did not fail closed",
    )?;
    server.expect_fenced(run)?;
    refusals += 1;

    // The same refusal through an ordinary command on a store opened after damage.
    let (root, dir) = fixture::fresh(run, &live.root, &live.dir, "code-exhaust-cli")?;
    corrupt_all(f, &dir, 0)?;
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
    refusals += 1;
    Ok(Exhaustion { refusals })
}
