use super::*;
use qoredb::{CellPolicy, PackMode};

fn policy(limit: usize, values: &[String]) -> Result<CellPolicy> {
    let (idle_bps, busy_bps) = match values {
        [] => (0, 0),
        [idle, busy] => (number(idle)? as u64, number(busy)? as u64),
        _ => return Err(HELP.into()),
    };
    let p = CellPolicy {
        extents: limit,
        idle_bps,
        busy_bps,
    };
    p.validate()?;
    Ok(p)
}

pub(super) fn run(
    action: &str,
    root: &Path,
    dir: &Path,
    rest: &[String],
    start: Instant,
    packed: bool,
) -> Result<Value> {
    let [token, width, options @ ..] = rest else {
        return Err(HELP.into());
    };
    let lanes = number(width)?;
    let (generation, pack, options) = if packed {
        let Some((generation, key)) = token.split_once(':') else {
            return Err("expected GENERATION:ROOT".into());
        };
        let [mode, options @ ..] = options else {
            return Err(HELP.into());
        };
        let selected = match mode.as_str() {
            "stripe" => PackMode::Stripe,
            "range" => PackMode::Range,
            _ => return Err("expected stripe or range".into()),
        };
        (generation, Some((key, selected)), options)
    } else {
        (token.as_str(), None, options)
    };
    if action == "build" {
        let [to] = options else {
            return Err(HELP.into());
        };
        let store = DomainStore::open_indexed(root, dir, 4, generation)?;
        if let Some((key, mode)) = pack {
            let (split, addresses, records) = store.pack_cells(Path::new(to), lanes, mode, key)?;
            return Ok(
                json!({"layout":store.layout(),"generation":generation,"root":key,"mode":mode,"build":split,
                "directory":store.directory_io(),"cold":store.io(),"addresses":addresses,"record_bytes":records}),
            );
        }
        let split = store.split_cells(Path::new(to), lanes)?;
        return Ok(
            json!({"layout":store.layout(),"generation":token,"build":split,
            "directory":store.directory_io(),"cold":store.io()}),
        );
    }
    let open = || match pack {
        Some((key, mode)) => DomainStore::open_packed(root, dir, generation, key, lanes, mode),
        None => DomainStore::open_cells(root, dir, generation, lanes),
    };
    let mut store = open()?;
    let mut v = json!({"generation":generation,"lanes":lanes,"layout":store.layout(),
        "open_us":elapsed(start),"cold":store.io(),"open_cells":store.cell_io(),"open_directory":store.directory_io(),
        "map_bytes":store.map_bytes(),"missing":store.missing(),"head":store.reader().info()?.head});
    if let Some((key, mode)) = pack {
        v["root"] = json!(key);
        v["mode"] = json!(mode);
        v["open_addresses"] = json!(store.pack_io());
    }
    match (action, options) {
        ("survey", [mask]) => {
            v["survey"] = json!(store.repairer().survey_cells(number(mask)?.try_into()?)?)
        }
        ("priority", [mask, rates @ ..]) => {
            use std::time::Duration;
            let started = Instant::now();
            let worker = store.maintain_priority_cells(
                policy(4096, rates)?,
                Duration::from_secs(60),
                number(mask)?.try_into()?,
            )?;
            let early = worker
                .wait_priority_after(0, Duration::from_secs(120))?
                .ok_or("priority pass timed out")?;
            v["priority_us"] = json!(elapsed(started));
            let all = worker
                .wait_after(0, Duration::from_secs(120))?
                .ok_or("complete pass timed out")?;
            worker.stop()?;
            v["pass_us"] = json!(elapsed(started));
            v["priority"] = json!(&*early);
            v["pass"] = json!(&*all);
        }
        ("watch", [interval, rates @ ..]) => {
            use std::time::Duration;
            let worker = store.maintain_cells(
                policy(4096, rates)?,
                Duration::from_millis(number(interval)? as u64),
            )?;
            let first = worker
                .wait_after(0, Duration::from_secs(120))?
                .ok_or("first sweep timed out")?;
            let next = worker
                .wait_after(first.pass, Duration::from_secs(120))?
                .ok_or("second sweep timed out")?;
            worker.stop()?;
            v["passes"] = json!([&*first, &*next]);
        }
        ("probe", []) => v["probe"] = probe::run(&store)?,
        ("return", [group]) => {
            v["return"] = json!(store.repairer().check_group(number(group)?, 0, 4096)?)
        }
        ("sweep", [target, limit, rates @ ..]) => {
            v["sweep"] = json!(
                store
                    .repairer()
                    .recover_cells(number(target)?, policy(number(limit)?, rates)?)?
            );
        }
        ("patch", [target]) if packed => {
            v["sweep"] = json!(
                store
                    .repairer()
                    .patch_packed(number(target)?, Default::default())?
            )
        }
        ("patrol", rates) => {
            v["patrol"] = json!(store.repairer().patrol_cells(policy(4096, rates)?)?)
        }
        ("mixed", [target, rates @ ..]) if rates.len() == 2 => {
            let target = number(target)?;
            let held = store.missing().trailing_zeros() as usize;
            if target >= 4 || store.missing().count_ones() != 1 || held == target {
                return Err("mixed cell sweep requires one other group offline".into());
            }
            let p = policy(4096, rates)?;
            v["mixed"] = mixed::run(&mut store, dir, target, held, "cells", None, Some(p))?;
            v["mixed_directory"] = json!(store.directory_io());
            if packed {
                v["mixed_addresses"] = json!(store.pack_io());
            }
            drop(store);
            let restart = Instant::now();
            store = open()?;
            v["restart_us"] = json!(elapsed(restart));
            mixed::replay(&mut store)?;
            v["probe"] = probe::run(&store)?;
        }
        _ => return Err(HELP.into()),
    }
    v["directory"] = json!(store.directory_io());
    if packed {
        v["addresses"] = json!(store.pack_io());
    }
    Ok(v)
}
