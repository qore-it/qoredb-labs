//! One damaged replica must retry the same expected object exactly once, and
//! every unusable copy — corrupt, missing, truncated or an unsafe file type —
//! must fence instead of serving unverified bytes.
use super::placement::Built;
use super::{Fixture, Host, Peer, Result, Run, ensure, evidence, fixture};
use std::path::{Path, PathBuf};

pub(super) struct Charges {
    pub verified: u64,
    pub attempts: u64,
    pub failovers: u64,
    pub corrupt: u64,
    pub missing: u64,
    pub read_bytes: u64,
    pub rejected: u64,
    pub refusals: u64,
}

fn corrupt(pool: &str, slot: u8, name: &str) -> Result<()> {
    let path = fixture::slot_path(pool, slot).join(name);
    let mut bytes = std::fs::read(&path)?;
    ensure(!bytes.is_empty(), "cannot corrupt an empty pool copy")?;
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(path, bytes)?;
    Ok(())
}

fn truncate(pool: &str, slot: u8, name: &str) -> Result<()> {
    let path = fixture::slot_path(pool, slot).join(name);
    let bytes = std::fs::read(&path)?;
    ensure(!bytes.is_empty(), "cannot truncate an empty pool copy")?;
    std::fs::write(path, &bytes[..bytes.len() / 2])?;
    Ok(())
}

fn legacy(f: &Fixture, name: &str) -> PathBuf {
    Path::new(&f.dir).join(name)
}

fn read(peer: &mut Peer, f: &Fixture, at: u64) -> Result<serde_json::Value> {
    let probe = fixture::point(f, at, &fixture::entity(at));
    let expected = f.history.expected(&probe)?;
    let answer = peer.rpc(probe)?;
    ensure(answer == expected, "a retried pool read changed its answer")?;
    Ok(answer)
}

fn open(run: &mut Run<'_>, root: &str, f: &Fixture, pool: &str, log: &'static str) -> Result<Host> {
    Host::pooled(run, root, f.store, Path::new(pool), &fixture::paused(), log)
}

fn refuse_copy(run: &mut Run<'_>, root: String, pool: String, reason: &str) -> Result<()> {
    run.refused(
        vec![
            "point".into(),
            root,
            fixture::entity(evidence::FIRST),
            "--at=3".into(),
            "--tier-pool".into(),
            pool,
        ],
        reason,
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, built: &Built) -> Result<Charges> {
    let names = fixture::names(f);
    let name = names[0].clone();
    let slots = fixture::slots(&name)?;
    let size = fixture::size(f, 0);
    let at = evidence::FIRST;
    let probe = fixture::point(f, at, &fixture::entity(at));
    let mut refusals = 0;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-charge")?;
    corrupt(&pool, slots[0], &name)?;
    let server = open(run, &root, f, &pool, "pool-charge.log")?;
    let mut peer = server.connect()?;
    let idle = fixture::status(&mut peer, f.store)?;
    ensure(
        idle.read_attempts == 0
            && idle.verified_reads == 0
            && idle.created == 0
            && idle.written_bytes == 0,
        "pool counters were not reset on bind",
    )?;
    read(&mut peer, f, at)?;
    let first = fixture::status(&mut peer, f.store)?;
    ensure(
        first.read_attempts == 2
            && first.verified_reads == 1
            && first.corrupt == 1
            && first.failovers == 1
            && first.missing == 0
            && first.rejected_bytes == size
            && first.read_bytes == 2 * size,
        "one corrupt replica did not fail over and charge the rejected bytes",
    )?;
    corrupt(&pool, slots[1], &name)?;
    read(&mut peer, f, at)?;
    let second = fixture::status(&mut peer, f.store)?;
    ensure(
        second.read_attempts == first.read_attempts + 3
            && second.verified_reads == first.verified_reads + 1
            && second.corrupt == first.corrupt + 2
            && second.failovers == first.failovers + 1
            && second.rejected_bytes == first.rejected_bytes + 2 * size
            && second.read_bytes == first.read_bytes + 3 * size,
        "a second corrupt replica did not retry the same expected object",
    )?;
    corrupt(&pool, slots[2], &name)?;
    ensure(
        peer.rpc(probe)
            .is_err_and(|e| e.to_string().contains("no verified pool replica")),
        "three corrupt copies did not fail closed",
    )?;
    refusals += 1;
    server.expect_fenced(run)?;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-unsafe")?;
    for slot in slots {
        let target = fixture::slot_path(&pool, slot).join(&name);
        std::fs::remove_file(&target)?;
        std::os::unix::fs::symlink(legacy(f, &name), &target)?;
        ensure(
            target.symlink_metadata()?.is_symlink(),
            "the unsafe file probe did not install a symbolic link",
        )?;
    }
    refuse_copy(run, root, pool, "storage:")?;
    refusals += 1;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-missing-copy")?;
    for slot in slots {
        std::fs::remove_file(fixture::slot_path(&pool, slot).join(&name))?;
    }
    refuse_copy(run, root, pool, "no verified pool replica")?;
    refusals += 1;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-truncated")?;
    for slot in slots {
        truncate(&pool, slot, &name)?;
    }
    refuse_copy(run, root, pool, "no verified pool replica")?;
    refusals += 1;

    Ok(Charges {
        verified: first.verified_reads,
        attempts: first.read_attempts,
        failovers: first.failovers,
        corrupt: first.corrupt,
        missing: first.missing,
        read_bytes: first.read_bytes,
        rejected: first.rejected_bytes,
        refusals,
    })
}
