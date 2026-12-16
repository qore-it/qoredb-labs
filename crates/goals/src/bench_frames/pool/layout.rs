//! Compare two physical representations of the same seed plus identical live writes.
use super::*;
mod costs;
use costs::{Links, links};
use sha2::{Digest, Sha256};

#[derive(Serialize)]
struct Arm {
    mode: &'static str,
    inventory: Inventory,
    objects: Vec<Object>,
    seal: placement::Status,
    compaction: Value,
    pool: crate::check_store::tier_pool::Status,
    catalog_before_close: u64,
    catalog_after_close: u64,
    close_us: u64,
    catalog_bytes: u64,
    allocated_catalog_bytes: u64,
    open_us: u64,
    load_us: u64,
    drain_us: u64,
    commit: LatencyRow,
    point: LatencyRow,
    model: Value,
    reads: Vec<Value>,
    first: Vec<Value>,
    balanced: Vec<Value>,
    links: Links,
}

pub(super) fn launch(
    case: &Case<Partition>,
    catalog: &Path,
    pool: &Path,
    compact: bool,
    coded: bool,
) -> Result<(Service, Connection)> {
    for slot in 0..8 {
        fs::create_dir(pool.join(format!("slot-{slot}")))?;
    }
    let name = if coded {
        "coded"
    } else if compact {
        "binary"
    } else {
        "plain"
    };
    let socket = case.sockets.socket(name)?;
    let options = ServiceOptions {
        serial: false,
        group_size: 1,
        max_clients: 4,
        maintenance: None,
        partition: Some(case.policy.clone()),
        tier: Some((
            pool.to_path_buf(),
            Tier {
                interval_ms: 1,
                paused: false,
            },
        )),
        tier_read: Some("frame".into()),
        tier_cache_bytes: None,
    };
    let file = case.dir.join(format!("{name}.log"));
    let service = if coded {
        Service::start_code(
            case.bin.path(),
            catalog,
            &socket,
            options,
            compact,
            &file,
            case.deadline,
        )?
    } else if compact {
        Service::start_compacting(
            case.bin.path(),
            catalog,
            &socket,
            options,
            true,
            &file,
            case.deadline,
        )?
    } else {
        Service::start_pool(
            case.bin.path(),
            catalog,
            &socket,
            options,
            &file,
            case.deadline,
        )?
    };
    ensure(
        service.ready().tier_pool == Some(!coded)
            && service.ready().compact_frames == Some(compact),
        "wrong placement or sealing readiness",
    )?;
    let connection = Connection::connect(service.socket(), case.deadline)?;
    Ok((service, connection))
}

#[derive(Serialize)]
pub(super) struct Load {
    pub seal: placement::Status,
    pub external: tier::Status,
    pub load_us: u64,
    pub drain_us: u64,
    pub commit: LatencyRow,
    pub point: LatencyRow,
}

pub(super) fn drive(case: &Case<Partition>, id: StoreId, c: &mut Connection) -> Result<Load> {
    let plan = case.plan;
    let pin = c.pin(Some(plan.operations as u64))?;
    ensure(
        pin.store_id == id
            && pin.branch_id == id
            && pin.branch == "main"
            && pin.sequence == plan.operations as u64,
        "layout comparison changed seed identity",
    )?;
    let mut commits = Vec::new();
    let mut points = Vec::new();
    let start = Instant::now();
    for i in 0..plan.operations {
        let row = plan.commit(1, i);
        let t = Instant::now();
        let receipt = c.commit(&row)?;
        commits.push(micros(t));
        ensure(
            receipt.store_id == id
                && receipt.sequence == (plan.operations + i + 1) as u64
                && receipt.events == 1,
            "receipt differs during sealing",
        )?;
        let j = plan.operations - 1 - i;
        let key = plan.entity(0, j);
        let t = Instant::now();
        let got = c.point(&pin, &key)?;
        points.push(micros(t));
        ensure(
            got.is_some_and(|v| matches_point(&v, id, j as u64 + 1, &key, &plan.payload(0, j))),
            "pinned seed read differs during sealing",
        )?;
    }
    let load_us = micros(start);
    let drain = Instant::now();
    let deadline = case.deadline.min(drain + Duration::from_secs(120));
    let (seal, external) = loop {
        let s = placement::Status::parse(c.call(json!({"op":"partitions"}))?)?;
        let external = tier::Status::parse(c.tier()?)?;
        ensure(
            s.store_id == id.0
                && s.head == plan.total_commits() as u64
                && s.options.as_ref() == Some(&case.policy)
                && external.store_id == id.0
                && external.head == s.head,
            "sealing or tier identity changed",
        )?;
        if !s.pending && !external.pending && s.through == external.through {
            break (s, external);
        }
        until(deadline)?;
    };
    let drain_us = micros(drain);
    Ok(Load {
        seal,
        external,
        load_us,
        drain_us,
        commit: summarize("commit", &commits),
        point: summarize("point", &points),
    })
}

fn exercise(
    case: &Case<Partition>,
    id: StoreId,
    catalog: &Path,
    pool: &Path,
    page: usize,
    compact: bool,
) -> Result<Arm> {
    let (mut server, mut c) = launch(case, catalog, pool, compact, false)?;
    let open_us = server.readiness().as_micros() as u64;
    let plan = case.plan;
    let Load {
        seal,
        external,
        load_us,
        drain_us,
        commit,
        point,
    } = drive(case, id, &mut c)?;
    let compaction = c.compaction()?;
    let media = crate::check_store::tier_pool::Status::parse(c.tier_pool()?)?;
    media.whole()?;
    media.bound(id.0)?;
    let proof = Status::parse(c.tier_reads()?)?;
    let info = case.history(&mut c, id, seal.through, seal.decoded_bytes)?;
    let file = catalog.join("store.qdb");
    let catalog_before_close = file.metadata()?.len();
    let closing = Instant::now();
    case.stop(&mut server, &mut c)?;
    let close_us = micros(closing);
    let catalog_after_close = file.metadata()?.len();
    let inv = inventory::inspect_pool(pool, id, plan.total_commits())?;
    let items = model::objects(&inv)?;
    let trial = Trial {
        case,
        id,
        catalog,
        pool,
        inv: &inv,
        items: &items,
    };
    let allocation = trial.inventory()?;
    ensure(
        allocation.iter().sum::<u64>() == inv.allocated_bytes
            && seal.through == inv.transactions
            && seal.partitions == inv.ranges
            && seal.moved_transactions == inv.transactions
            && seal.packed_frame_bytes == inv.frame_bytes
            && seal.stored_frame_bytes == info.stored_frame_bytes
            && seal.moved_bytes == inv.frame_bytes
            && seal.batches == inv.ranges
            && seal.decoded_bytes == inv.frames.iter().map(|f| u64::from(f.decoded)).sum::<u64>()
            && external.frame_bytes == inv.frame_bytes
            && external.file_bytes == inv.object_bytes
            && external.partitions == inv.ranges
            && external.moves == inv.ranges
            && external.reused_bytes == 0
            && external.written_bytes == inv.object_bytes
            && proof.mode == "frame"
            && proof.store_id == id.0
            && proof.head == info.head
            && proof.through == inv.transactions
            && proof.built_ranges == inv.ranges
            && proof.built_transactions == inv.transactions
            && proof.backfill_bytes == 0
            && media.head == info.head
            && media.external_through == inv.transactions
            && media.external_ranges == inv.ranges
            && media.external_bytes == inv.object_bytes
            && media.created == 3 * inv.ranges
            && media.reused == 0
            && media.written_bytes == 3 * inv.object_bytes
            && media.readback_bytes == 3 * inv.object_bytes,
        "layout accounting differs from the verified pool",
    )?;
    let mut reads = vec![trial.read_pass(0)?];
    for mask in model::outages() {
        reads.push(trial.outage(mask)?);
    }
    trial.inventory()?;
    let mut first = Vec::new();
    let mut balanced = Vec::new();
    for slot in 0..8 {
        for choose in [slot % 2 == 1, slot % 2 == 0] {
            let measured = trial.rebuild(slot, page, choose)?;
            if choose {
                balanced.push(measured);
            } else {
                first.push(measured);
            }
        }
    }
    reads.push(trial.read_pass(0)?);
    let logical = inv.transactions * plan.payload_bytes as u64;
    let model = model::price(&items, logical);
    let links = links(&items, logical, &first, &balanced)?;
    let meta = file.metadata()?;
    Ok(Arm {
        mode: if compact { "compact" } else { "original" },
        catalog_before_close,
        catalog_after_close,
        close_us,
        catalog_bytes: meta.len(),
        allocated_catalog_bytes: meta.blocks() * 512,
        inventory: inv,
        objects: items,
        seal,
        compaction,
        pool: media,
        open_us,
        load_us,
        drain_us,
        commit,
        point,
        model,
        reads,
        first,
        balanced,
        links,
    })
}

// Independent codec oracle for this workload's single, untimed, first-version puts.
pub(super) fn binary(plan: Workload, id: StoreId, index: usize, decoded: u32) -> (u64, [u8; 32]) {
    let (client, op) = (index / plan.operations, index % plan.operations);
    let mut bytes = b"QTF1\x02".to_vec();
    bytes.extend(decoded.to_be_bytes());
    bytes.extend(id.0);
    bytes.extend((index as u64 + 1).to_be_bytes());
    bytes.extend(1u16.to_be_bytes());
    let request = plan.request_id(client, op);
    let key = plan.entity(client, op);
    bytes.extend((request.len() as u16).to_be_bytes());
    bytes.extend(request.as_bytes());
    bytes.push(0);
    bytes.extend((key.len() as u16).to_be_bytes());
    bytes.extend(key.as_bytes());
    bytes.extend((plan.payload_bytes as u32).to_be_bytes());
    bytes.extend(plan.payload(client, op).as_bytes());
    (bytes.len() as u64 + 32, Sha256::digest(bytes).into())
}

fn compare(plan: Workload, id: StoreId, original: &Arm, compact: &Arm) -> Result<Value> {
    let before = &original.inventory;
    let after = &compact.inventory;
    ensure(
        before.transactions == after.transactions
            && before.ranges == after.ranges
            && before
                .objects
                .iter()
                .map(|o| o.1)
                .eq(after.objects.iter().map(|o| o.1))
            && original.seal.decoded_bytes == compact.seal.decoded_bytes,
        "compaction changed the sealed boundaries or logical work",
    )?;
    let mut changed = 0;
    for (i, (a, b)) in before.frames.iter().zip(&after.frames).enumerate() {
        let (len, hash) = binary(plan, id, i, a.decoded);
        ensure(
            a.codec < 2 && a.decoded == b.decoded,
            "input was compact or declared length changed",
        )?;
        if before.sizes[i].0 > len {
            ensure(
                b.codec == 2 && after.sizes[i].0 == len && b.digest == hash,
                "compact transaction differs from independent encoding",
            )?;
            changed += 1;
        } else {
            ensure(
                a == b && before.sizes[i].0 == after.sizes[i].0,
                "larger frame replaced an existing winner",
            )?;
        }
    }
    let saved = before
        .frame_bytes
        .checked_sub(after.frame_bytes)
        .ok_or_else(|| qoredb_goals::GoalError::Invalid("compact arm grew".into()))?;
    ensure(
        compact.seal.stored_frame_bytes.checked_add(saved)
            == Some(original.seal.stored_frame_bytes)
            && after.object_bytes.checked_add(saved) == Some(before.object_bytes),
        "compaction changed more than the sealed frame sizes",
    )?;
    for (arm, enabled) in [(original, false), (compact, true)] {
        let measured = |n: u64| if enabled { n } else { 0 };
        ensure(
            arm.compaction
                == json!({"store_id":id,"head":plan.total_commits(),"through":before.transactions,
            "enabled":enabled,"compact_layout":enabled && changed>0,"batches":measured(before.ranges),
            "transactions":measured(before.transactions),"compacted":measured(changed),
            "preserved":measured(before.transactions-changed),"input_bytes":measured(before.frame_bytes),
            "output_bytes":measured(after.frame_bytes),"saved_bytes":measured(saved)}),
            "reported compaction disagrees with independently priced transactions",
        )?;
    }
    let fixed: Vec<_> = original
        .objects
        .iter()
        .zip(&compact.objects)
        .map(|(a, b)| Object {
            code_slots: None,
            name: a.name.clone(),
            slots: a.slots,
            bytes: b.bytes,
            end: a.end,
        })
        .collect();
    let logical = before.transactions * plan.payload_bytes as u64;
    let fixed_price = model::price(&fixed, logical);
    let fixed_links = costs::simulate(&fixed, logical);
    let service = |inv: &Inventory, price: &Value, links: &Links| {
        costs::service(before.frame_bytes, inv, price, links)
    };
    Ok(
        json!({"compacted":changed,"saved_bytes":saved,"replicated_saved_bytes":3*saved,
        "fixed_route_sensitivity":fixed_price,"fixed_route_links":fixed_links,
        "foreground":{"original":service(before,&original.model,&original.links),
            "compact":service(after,&compact.model,&compact.links),
            "fixed_route":service(after,&fixed_price,&fixed_links)}}),
    )
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let page = number(cli, "ranges", 16)?;
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    let (mut case, root, _) = configure(cli)?;
    case.plan.clients = 2;
    let mut arms = Vec::new();
    let result = (|| -> Result<Value> {
        let (id, package) = case.seed()?;
        for (name, compact) in [("original", false), ("compact", true)] {
            let db = case.restore(name, &package)?;
            let pool = fresh_work(&root.join(name))?;
            arms.push(exercise(&case, id, &db, &pool, page, compact)?);
        }
        compare(case.plan, id, &arms[0], &arms[1])
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-layout/v1","status":status,"qualification":"none",
        "binary":case.bin.artifact(),"workload":case.plan.row(),"partition":case.policy,"ranges":page,
        "pools":root,"arms":arms,"comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        if let Ok(delta) = &result {
            for arm in &arms {
                println!(
                    "{} · {} B per copy · {} B allocated · donor peak {} → {} B (bound {} B) · commit p95 {} us",
                    arm.mode,
                    arm.inventory.object_bytes,
                    arm.inventory.allocated_bytes,
                    arm.links.first_peak,
                    arm.links.balanced_peak,
                    arm.links.lower_bound,
                    arm.commit.p95_us
                );
            }
            println!(
                "{} smaller frames · {} B saved across three copies",
                delta["compacted"], delta["replicated_saved_bytes"]
            );
        } else if let Err(e) = &result {
            eprintln!("benchmark failure: {e}");
        }
        println!("{status} · local generated history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
