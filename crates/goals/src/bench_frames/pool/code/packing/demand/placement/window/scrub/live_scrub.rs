use super::inspect::{Check, count};
use super::*;

fn private_copy(t: &Trial<'_>, tag: &str) -> Result<PathBuf> {
    let dest = fresh_work(&t.case.dir.join(tag))?;
    let prior = t.catalog.join("store.qdb");
    let next = dest.join("store.qdb");
    let meta = prior.symlink_metadata()?;
    ensure(
        meta.is_file() && meta.nlink() == 1 && meta.len() > 0,
        "invalid private catalog",
    )?;
    ensure(
        fs::copy(&prior, &next)? == meta.len() && sha256_file(&prior)? == sha256_file(&next)?,
        "catalog copy changed before mixed trial",
    )?;
    Ok(dest)
}

fn attach<'a>(t: &'a Trial<'_>, catalog: &'a Path) -> Trial<'a> {
    Trial {
        case: t.case,
        catalog,
        id: t.id,
        pool: t.pool,
        inv: t.inv,
        items: t.items,
    }
}

fn park(t: &Trial<'_>, w: usize) -> Result<()> {
    for i in w * 2..w * 2 + 2 {
        fs::rename(t.slot(i), t.pool.join(format!("offline-{i}")))?;
    }
    Ok(())
}

fn restore(t: &Trial<'_>, w: usize) -> Result<()> {
    for i in w * 2..w * 2 + 2 {
        let offline = t.pool.join(format!("offline-{i}"));
        match offline.symlink_metadata() {
            Ok(meta) => {
                ensure(
                    meta.is_dir()
                        && t.slot(i)
                            .symlink_metadata()
                            .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
                    "held directory or destination changed",
                )?;
                fs::rename(offline, t.slot(i))?;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

fn start(t: &Trial<'_>, config: &Config, tag: &str) -> Result<(Service, Connection)> {
    let case = t.case;
    let socket = case.sockets.socket("renew")?;
    let options = ServiceOptions {
        max_clients: 4,
        serial: false,
        group_size: 1,
        maintenance: None,
        partition: None,
        tier: Some((
            t.pool.to_owned(),
            Tier {
                interval_ms: 25,
                paused: true,
            },
        )),
        tier_read: Some("frame".into()),
        tier_cache_bytes: None,
    };
    let server = if let Some(p) = config.workers {
        Service::start_extents(
            case.bin.path(),
            t.catalog,
            &socket,
            options,
            crate::bench_server::process::ExtentBinding {
                width: None,
                mode: None,
                packing: None,
                shared: false,
                scrub_ms: Some(config.interval_ms),
                batch: p.batch,
                lanes: p.lanes,
                reflink: false,
            },
            &case.dir.join(format!("{tag}.log")),
            case.deadline,
        )?
    } else {
        Service::start_scrub(
            case.bin.path(),
            t.catalog,
            &socket,
            options,
            config.interval_ms,
            &case.dir.join(format!("{tag}.log")),
            case.deadline,
        )?
    };
    let ready = server.ready();
    ensure(
        ready.store_id == t.id
            && ready.code_placement.as_deref() == Some(config.policy)
            && ready.code_scrub_ms == Some(config.interval_ms)
            && ready.tier_code == Some(true),
        "wrong scrub readiness, layout or store",
    )?;
    let c = Connection::connect(server.socket(), case.deadline)?;
    Ok((server, c))
}

fn exercise(
    t: &Trial<'_>,
    h: &History,
    loss: Outage,
    config: &Config,
    marker: u64,
    tag: &str,
) -> Result<Value> {
    let case = t.case;
    let started = Instant::now();
    let (mut server, mut c) = start(t, config, tag)?;
    let check = Check {
        t,
        loss,
        interval_ms: config.interval_ms,
        marker,
        already_rebuilt: false,
    };
    let early = c.code_scrub()?;
    check.sample(&early, case.plan.total_commits() as u64, false)?;
    let load = Instant::now();
    let traffic = mixed::exercise(t, h, &server, &mut c)?;
    let mixed_us = micros(load);
    let later = c.code_scrub()?;
    let head = c.info()?.head;
    check.sample(&later, head, false)?;
    let beginning = count(&early, "ranges")?;
    let end = count(&later, "ranges")?;
    ensure(
        beginning <= end && head > case.plan.total_commits() as u64,
        "missing growth or scrub rewind",
    )?;
    let wait = check.wait(&mut c, head, false, later)?;
    let repair_upper_us = micros(started);
    let first_work = config
        .workers
        .map(|p| p.check(t, &mut c, head, 1))
        .transpose()?;
    check.foreground(&mut c)?;
    let returning = Instant::now();
    restore(t, loss.held)?;
    ensure(
        c.code_scrub_return(loss.held as u8)?,
        "operator did not admit the restored pair",
    )?;
    let first = c.code_scrub()?;
    let complete = check.wait(&mut c, head, true, first)?;
    let return_upper_us = micros(returning);
    let final_work = config
        .workers
        .map(|p| p.check(t, &mut c, head, 2))
        .transpose()?;
    ensure(
        complete["work"] == wait["work"],
        "return rewrote the first pass",
    )?;
    check.foreground(&mut c)?;
    let ticks = live::cpu(server.pid());
    case.stop(&mut server, &mut c)?;
    let mut row = json!({"group":loss.group,"withhold":loss.held,"first":wait,"last":complete,
        "mixed":traffic,"mixed_us":mixed_us,"ranges_before":beginning,"ranges_after":end,
        "observed_progress":end>beginning,"open_to_waiting_upper_us":repair_upper_us,
        "return_upper_us":return_upper_us,"cpu_ticks":ticks});
    if let (Some(a), Some(b)) = (first_work, final_work) {
        ensure(
            b["scrub_us"].as_u64() >= a["scrub_us"].as_u64(),
            "scrub time moved backwards",
        )?;
        row["workers"] = json!({"repair":a,"total":b});
    }
    Ok(row)
}

pub(super) fn restart(t: &Trial<'_>, config: &Config, marker: u64) -> Result<Value> {
    let loss = Outage { group: 0, held: 1 };
    let catalog = private_copy(t, "restart")?;
    let t = &attach(t, &catalog);
    let head = t.case.plan.total_commits() as u64;
    measure::remove_group(t, loss.group)?;
    let result = (|| -> Result<Value> {
        park(t, loss.held)?;
        let mut check = Check {
            t,
            loss,
            interval_ms: config.interval_ms,
            marker,
            already_rebuilt: false,
        };
        let (mut server, mut c) = start(t, config, "pre-kill")?;
        let first = c.code_scrub()?;
        let waiting = check.wait(&mut c, head, false, first)?;
        ensure(
            server.kill()?,
            "lost pre-return service before deliberate interruption",
        )?;
        drop((server, c));
        check.already_rebuilt = true;
        let opened = Instant::now();
        let (mut server, mut c) = start(t, config, "recheck")?;
        let sample = c.code_scrub()?;
        let repeated = check.wait(&mut c, head, false, sample)?;
        let recheck_upper_us = micros(opened);
        restore(t, loss.held)?;
        ensure(c.code_scrub_return(1)?, "return after interruption refused")?;
        let sample = c.code_scrub()?;
        let complete = check.wait(&mut c, head, true, sample)?;
        ensure(
            complete["work"] == repeated["work"],
            "recheck was not retained through return",
        )?;
        t.case.stop(&mut server, &mut c)?;
        Ok(
            json!({"before":waiting,"rechecked":repeated,"completed":complete,
            "rechecked_body_bytes":3*share(t.items),"recheck_upper_us":recheck_upper_us}),
        )
    })();
    restore(t, loss.held)?;
    let evidence = result?;
    measure::unchanged(t)?;
    Ok(evidence)
}

pub(in crate::bench_frames::pool::code::packing::demand::placement::window) fn observe(
    t: &Trial<'_>,
    h: &History,
    loss: Outage,
    config: &Config,
    marker: u64,
) -> Result<Value> {
    measure::unchanged(t)?;
    let label = config.workers.map_or("renew", |p| p.label);
    let tag = format!("{label}-{}-{}", loss.group, loss.held);
    let automatic = private_copy(t, &tag)?;
    let control = private_copy(t, &format!("{tag}-off"))?;
    let active = attach(t, &automatic);
    let baseline = attach(t, &control);
    let parked = || parked(&baseline, h, loss, &tag);
    let automatic = || {
        measure::remove_group(t, loss.group)?;
        let outcome =
            park(t, loss.held).and_then(|()| exercise(&active, h, loss, config, marker, &tag));
        restore(t, loss.held)?;
        outcome
    };
    let (mut result, (traffic, elapsed)) = if config.reverse {
        (automatic()?, parked()?)
    } else {
        let prior = parked()?;
        (automatic()?, prior)
    };
    for k in [
        "seed", "growth", "conflict", "guard", "outcomes", "replay", "range",
    ] {
        ensure(
            result["mixed"][k] == traffic[k],
            "mixed controls produced different logical results",
        )?;
    }
    ensure(
        result["mixed"]["reader"]["points"] == traffic["reader"]["points"]
            && result["mixed"]["search"]["rank"] == traffic["search"]["rank"],
        "foreground offer or rank changed",
    )?;
    result["parked_mixed"] = traffic;
    result["parked_mixed_us"] = json!(elapsed);
    measure::unchanged(t)?;
    for (store, key) in [(&active, "mixed"), (&baseline, "parked_mixed")] {
        let (mut server, mut c) = measure::bind(store, &format!("{tag}-{key}"), None)?;
        let reset = c.code_scrub()?;
        ensure(
            reset["phase"] == "disabled"
                && reset["passes"] == 0
                && reset["verified_ranges"] == 0
                && c.tier_code()?["available_mask"] == 255,
            "cold bind retained credit or omitted a member",
        )?;
        mixed::verify(store, h, &mut c, &result[key])?;
        t.case.stop(&mut server, &mut c)?;
    }
    measure::unchanged(t)?;
    Ok(result)
}

fn parked(t: &Trial<'_>, h: &History, loss: Outage, tag: &str) -> Result<(Value, u64)> {
    measure::unchanged(t)?;
    let mut empty = Vec::new();
    let result = (|| -> Result<_> {
        park(t, loss.held)?;
        park(t, loss.group)?;
        for i in 2 * loss.group..2 * loss.group + 2 {
            fs::create_dir(t.slot(i))?;
            empty.push(i);
        }
        let (mut server, mut c) = measure::bind(t, &format!("{tag}-idle"), None)?;
        let idle = c.code_scrub()?;
        ensure(
            idle["phase"] == "disabled" && idle["passes"] == 0 && idle["verified_ranges"] == 0,
            "disabled control performed scrub work",
        )?;
        let start = Instant::now();
        let traffic = mixed::exercise(t, h, &server, &mut c)?;
        let elapsed = micros(start);
        t.case.stop(&mut server, &mut c)?;
        Ok((traffic, elapsed))
    })();
    for i in empty {
        fs::remove_dir(t.slot(i))?;
    }
    restore(t, loss.group)?;
    restore(t, loss.held)?;
    result
}
