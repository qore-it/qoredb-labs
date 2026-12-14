use crate::{
    R, changes, directory, model,
    physical::{Environment, Grant, Io, Query, Response, Service},
    store,
};
use qoredb_goals::{
    canonical::sha256_hex,
    edge::{self, canopy::WIDTH, temporal::open},
    weave::{self, BAND, KEYS},
};
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Serialize)]
pub struct Controls {
    interrupted: Value,
    verified_records: usize,
    rejected: Vec<&'static str>,
    rehashed_wrong: usize,
    sibling_positions: usize,
    changes: changes::Checks,
    pub complete_unselected: bool,
}

impl Controls {
    pub fn valid(&self) -> bool {
        self.interrupted["child_killed"] == true
            && self.interrupted["reopened_old"] == true
            && self.interrupted["signal"] == 9
            && self.interrupted["selected_during_install"] == 1
            && self.complete_unselected
            && self.verified_records == 12800
            && self.rehashed_wrong > 0
            && self.changes.transactions == 396
            && self.changes.members == 6336
            && self.sibling_positions == 54
            && self.rejected.len() == 12
    }
}

fn verified(dir: &Path, plan: &[u8; 32], env: &Environment, shapes: &[&str]) -> R<usize> {
    let mut count = 0;
    for (i, shape) in shapes.iter().enumerate() {
        if model::facts(shape, plan)? != env.feeds[i].runs {
            return Err("foreign history".into());
        }
        for (run, facts) in env.feeds[i].runs.iter().enumerate() {
            let material = store::seal(shape, run, plan, facts)?;
            let source = &env.sources[i][run];
            let bytes = store::read(&store::records_path(dir, shape, run))?;
            if material.records != bytes
                || material.root != source.root
                || source.id != store::run_id(plan, shape, run)
                || material.commitment
                    != store::read(&store::side_path(dir, shape, run, "commitment"))?.as_slice()
            {
                return Err("protected log did not reproduce the admitted run".into());
            }
            for (j, record) in bytes.as_chunks::<WIDTH>().0.iter().enumerate() {
                let ordinal = j / edge::PAGES;
                let decoded = open(record, &source.root, &source.id, ordinal, j % edge::PAGES)?;
                for (slot, v) in decoded.facts.iter().enumerate() {
                    if v != env.feeds[i].fact(run, ordinal / KEYS, slot, ordinal % KEYS) {
                        return Err("table differs from replay".into());
                    }
                }
                count += 1;
            }
        }
    }
    Ok(count)
}

fn reject_map(dir: &Path, env: &Environment, held: &mut Vec<&'static str>) -> R<usize> {
    let paths = directory::paths_of(&env.feeds[0]);
    let mut map = directory::expect(&paths, "Ticks", 2)?;
    let mut bad = map.bytes.clone();
    bad[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    if directory::validate(
        &bad[..bad.len() - weave::PAGE],
        &map.pointers,
        &map.sizes,
        0,
        2,
    )
    .is_ok()
    {
        return Err("page omission accepted".into());
    }
    held.push("omission");
    let events = env.feeds[0].path(0, 0);
    let mut diff = 0;
    for cut in 0..=events.len() {
        for t in model::bounds(&events) {
            if weave::route("Ticks", 2, &bad[..map.sizes[0]], cut, t)?
                != model::winner(&events, cut, t).map(|e| e.pos)
            {
                diff += 1;
            }
        }
    }
    map.pages = directory::Placed::pages(&bad);
    map.bytes = bad;
    directory::validate(&map.bytes, &map.pointers, &map.sizes, 0, 2)?;
    if directory::Reader::open(dir, "Forward", "Ticks", &map, 2).is_ok()
        || map.pages == directory::expect(&paths, "Ticks", 2)?.pages
    {
        return Err("rehashed wrong map accepted".into());
    }
    held.push("substituted_map");
    Ok(diff)
}

fn probes(dir: &Path, env: &Environment, held: &mut Vec<&'static str>) -> R<usize> {
    let paths = directory::paths_of(&env.feeds[2]);
    let expected = directory::expect(&paths, "Pruned", 2)?;
    let map = directory::Reader::open(dir, "Corrections", "Pruned", &expected, 2)?;
    let old = env.pin;
    let service = Service {
        map: &map,
        files: &env.sources[2],
        layout: "Pruned",
        authority: old,
    };
    let mut io = Io::default();
    let q = Query {
        key: 0,
        branch: 1,
        cut: 19,
        bound: 3_000_009,
        cold: true,
    };
    let v = *env.feeds[2].fact(1, 1, 0, 0);
    if !matches!(service.point(q,old,old,&mut io)?,Response::Live(f,_) if f==v)
        || service.point(Query { cut: 18, ..q }, old, old, &mut io)? != Response::Absent
    {
        return Err("correction missed across the boundary".into());
    }
    let erased = Grant {
        purged: Some(v.version),
        ..old
    };
    let mask = Grant { mask: 1, ..old };
    let stale = Grant { epoch: 1, ..old };
    let former = Grant {
        pin: store::hex32(&sha256_hex(&store::generation_bytes(dir, 1)?))?,
        ..old
    };
    for (name, start, now) in [
        ("withdraw", old, mask),
        ("purge_during", old, erased),
        ("old_pin", former, old),
        ("stale", old, stale),
        ("unauthorized", mask, mask),
    ] {
        if service.point(q, start, now, &mut io)? != Response::Denied {
            return Err("stale payload released".into());
        }
        held.push(name);
    }
    let redacted = Service {
        authority: erased,
        ..service
    };
    if redacted.point(q, erased, erased, &mut io)? != Response::NotRetained {
        return Err("purged winner resurrected".into());
    }
    held.push("erasure");
    let deletion = *env.feeds[2].fact(1, 1, 1, 0);
    let restored = *env.feeds[2].fact(1, 1, 2, 0);
    let erased_restore = Grant {
        purged: Some(restored.version),
        ..old
    };
    let after = Query {
        bound: restored.effective,
        cut: 21,
        ..q
    };
    let limited = Service {
        authority: erased_restore,
        ..service
    };
    if limited.point(after, erased_restore, erased_restore, &mut io)? != Response::NotRetained
        || !matches!(service.point(Query{cut:19,..after},old,old,&mut io)?,Response::Live(f,_) if f==v)
    {
        return Err("purged restore fell back across the frontier".into());
    }
    let tomb = Query {
        bound: deletion.effective,
        cut: 20,
        ..q
    };
    if service.point(tomb, old, old, &mut io)? != Response::Deleted(deletion)
        || !matches!(service.point(Query{bound:restored.effective,cut:21,..q},old,old,&mut io)?,Response::Live(f,_) if f==restored)
        || matches!(
            service.point(Query { branch: 2, ..tomb }, old, old, &mut io)?,
            Response::Deleted(_)
        )
    {
        return Err("wrong branch deletion or restore".into());
    }
    held.push("resurrection");
    let mut equal = 0;
    for run in 0..2 {
        for slot in 0..BAND {
            for branch in 1..=3 {
                let member = env.feeds[2].fact(run, branch, slot, 0);
                let sibling = env.feeds[2].fact(run, branch % 3 + 1, slot, 0);
                if member.position != sibling.position || member.version == sibling.version {
                    return Err("sibling alias".into());
                }
                equal += 1;
            }
        }
    }
    Ok(equal)
}

pub fn audit(
    dir: &Path,
    plan: &[u8; 32],
    env: &Environment,
    manifest: &Value,
    shapes: &[&str],
) -> R<Controls> {
    let evidence = store::read_interrupt_evidence(dir)?;
    if !store::verify_partial(dir)?
        || evidence["old_pin"] != sha256_hex(&store::generation_bytes(dir, 1)?)
        || evidence["gen2_complete"] != true
        || manifest["plan_sha256"] != store::to_hex(plan)
    {
        return Err("invalid recovery evidence".into());
    }
    let mut rejected = vec![];
    if store::open_generation(dir, 1).is_ok() {
        return Err("stale generation opened".into());
    }
    rejected.push("old_generation");
    let mut bytes = store::read(&store::records_path(dir, "Forward", 1))?;
    bytes.truncate(WIDTH);
    let good = &env.sources[0][1];
    let other = &env.sources[0][0];
    open(&bytes, &good.root, &good.id, 0, 0)?;
    if open(&bytes, &other.root, &other.id, 0, 0).is_ok() {
        return Err("wrong run accepted".into());
    }
    rejected.push("other_run");
    bytes[200] ^= 1;
    if open(&bytes, &good.root, &good.id, 0, 0).is_ok() {
        return Err("corruption accepted".into());
    }
    rejected.push("bad_guard");
    let rehashed_wrong = reject_map(dir, env, &mut rejected)?;
    let sibling_positions = probes(dir, env, &mut rejected)?;
    Ok(Controls {
        complete_unselected: evidence["unselected_rejected"] == true,
        interrupted: evidence,
        verified_records: verified(dir, plan, env, shapes)?,
        rejected,
        rehashed_wrong,
        sibling_positions,
        changes: changes::exercise(env)?,
    })
}
