//! Correlated pair loss: losing two whole slot pairs must still answer from the
//! last surviving assignment. An object with no assigned copy, or with only an
//! unassigned sibling, must fail closed instead of returning unverified bytes.
use super::placement::Built;
use super::{Fixture, Host, Result, Run, ensure, evidence, fixture, tier_pool};
use std::path::Path;

pub(super) struct Loss {
    pub cases: u64,
    pub answers: u64,
    pub failovers: u64,
    pub masks: [u8; 6],
    pub missing: u64,
    pub refused_cases: u64,
    pub refused_answers: u64,
}

fn pair_bits(pair: u8) -> u8 {
    3u8 << (2 * pair)
}

fn remove_pair(pool: &str, pair: u8) -> Result<()> {
    for slot in [2 * pair, 2 * pair + 1] {
        std::fs::remove_dir_all(fixture::slot_path(pool, slot))?;
    }
    Ok(())
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, built: &Built) -> Result<Loss> {
    let names = fixture::names(f);
    let assigned = fixture::slots(&names[0])?;
    let mut masks = [0; 6];
    let mut index = 0;
    let (mut total, mut missing, mut failovers) = (0, 0, 0);
    for a in 0..tier_pool::PAIRS {
        for b in a + 1..tier_pool::PAIRS {
            let label = format!("pool-loss-{a}-{b}");
            let (root, pool) = fixture::fresh(run, &built.root, &built.pool, &label)?;
            remove_pair(&pool, a)?;
            remove_pair(&pool, b)?;
            let server = Host::pooled(
                run,
                &root,
                f.store,
                Path::new(&pool),
                &fixture::paused(),
                &format!("{label}.log"),
            )?;
            let mut peer = server.connect()?;
            let answers = f.history.capture(&mut peer)?;
            let s = fixture::status(&mut peer, f.store)?;
            ensure(
                answers.len() == 27
                    && s.enabled
                    && s.available_mask == !(pair_bits(a) | pair_bits(b))
                    && s.verified_reads == built.facts.lookups
                    && s.corrupt == 0
                    && s.rejected_bytes == 0,
                "paired outage changed a result, member mask or successful read count",
            )?;
            masks[index] = s.available_mask;
            index += 1;
            total += answers.len() as u64;
            missing += s.missing;
            failovers += s.failovers;
            server.finish(run)?;
        }
    }
    ensure(
        failovers == 3 * built.facts.lookups && missing == 4 * built.facts.lookups,
        "degraded read charges disagree with the six losses",
    )?;

    let at = evidence::FIRST;
    let entity = fixture::entity(at);
    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-no-copy")?;
    for slot in assigned {
        std::fs::remove_file(fixture::slot_path(&pool, slot).join(&names[0]))?;
    }
    run.refused(
        vec![
            "point".into(),
            root,
            entity.clone(),
            format!("--at={at}"),
            "--tier-pool".into(),
            pool,
        ],
        "no verified pool replica",
    )?;

    let (root, pool) = fixture::fresh(run, &built.root, &built.pool, "pool-sibling")?;
    for slot in assigned {
        std::fs::remove_file(fixture::slot_path(&pool, slot).join(&names[0]))?;
    }
    let sibling = (0..tier_pool::MEMBERS)
        .find(|slot| !assigned.contains(slot))
        .ok_or_else(|| super::invalid("the pool has no unassigned slot"))?;
    std::fs::copy(
        Path::new(&f.dir).join(&names[0]),
        fixture::slot_path(&pool, sibling).join(&names[0]),
    )?;
    run.refused(
        vec![
            "point".into(),
            root,
            entity,
            format!("--at={at}"),
            "--tier-pool".into(),
            pool,
        ],
        "no verified pool replica",
    )?;
    Ok(Loss {
        cases: index as u64,
        answers: total,
        failovers,
        masks,
        missing,
        refused_cases: 2,
        refused_answers: 0,
    })
}
