//! Matched, live coded histories. A dependent point pays for both proven frames.
use super::*;
use crate::bench_server::process::{PackingBinding, PlacementBinding, ProofBinding};
use history::History;
mod demand;
mod history;
mod ledger;
mod limits;
mod measure;
pub(crate) use demand::placement::domain_history;

const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "operations",
    "partition-rows",
    "payload-bytes",
    "ranges",
    "shape",
    "keys",
    "budget",
];

pub(crate) fn handles(command: &str) -> bool {
    matches!(
        command,
        "bench-pack"
            | "bench-demand"
            | "bench-proof"
            | "bench-placement"
            | "bench-window"
            | "bench-scrub"
            | "bench-extent"
    )
}

pub(crate) fn flags(cli: &Cli) -> &'static [&'static str] {
    match cli.command.as_str() {
        "bench-demand" => demand::FLAGS,
        "bench-proof" => demand::proofs::FLAGS,
        "bench-placement" => demand::placement::FLAGS,
        "bench-window" => demand::placement::window::FLAGS,
        "bench-scrub" => demand::placement::window::scrub::FLAGS,
        "bench-extent" => demand::placement::window::extents::FLAGS,
        _ => FLAGS,
    }
}

#[derive(Serialize)]
struct Arm {
    mode: &'static str,
    inventory: Inventory,
    seal: placement::Status,
    packing: Value,
    compaction: Value,
    placement: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    code_layout: Option<Value>,
    proof_bytes: u64,
    load_us: u64,
    drain_us: u64,
    close_us: u64,
    catalog_bytes: u64,
    commit: LatencyRow,
    point: LatencyRow,
    passes: Vec<measure::Pass>,
    repairs: Vec<measure::Loss>,
    prices: Vec<Value>,
    assessment: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    demand: Option<demand::Observed>,
}

fn place(
    case: &Case<Partition>,
    history: &History,
    id: StoreId,
    catalog: &Path,
    pool: &Path,
    mode: &'static str,
    stream: Option<demand::Stream<'_>>,
) -> Result<Arm> {
    for i in 0..8 {
        fs::create_dir(pool.join(format!("slot-{i}")))?;
    }
    let socket = case.sockets.socket(mode)?;
    let log = case.dir.join(format!(
        "{}.log",
        catalog.file_name().unwrap_or_default().to_string_lossy()
    ));
    let options = ServiceOptions {
        max_clients: 4,
        serial: false,
        group_size: 1,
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
    let layout = stream.and_then(|s| s.layout);
    let mut server = if let Some(policy) = layout {
        Service::start_placement(
            case.bin.path(),
            catalog,
            &socket,
            options,
            PlacementBinding {
                mode: policy,
                packing: Some(mode),
                shared: true,
            },
            &log,
            case.deadline,
        )?
    } else if let Some(shared) = stream.and_then(|s| s.shared) {
        Service::start_proofs(
            case.bin.path(),
            catalog,
            &socket,
            options,
            ProofBinding {
                route: "code",
                packing: Some(mode),
                shared,
            },
            &log,
            case.deadline,
        )?
    } else if mode == "off" {
        Service::start_code(
            case.bin.path(),
            catalog,
            &socket,
            options,
            true,
            &log,
            case.deadline,
        )?
    } else {
        Service::start_packing(
            case.bin.path(),
            catalog,
            &socket,
            options,
            PackingBinding {
                mode,
                route: "code",
            },
            &log,
            case.deadline,
        )?
    };
    ensure(
        server.ready().store_id == id
            && server.ready().tier_code == Some(true)
            && server.ready().compact_frames == Some(true)
            && server.ready().frame_packing.as_deref() == Some(mode),
        "packing mode, tier or identity not confirmed at readiness",
    )?;
    let mut c = Connection::connect(server.socket(), case.deadline)?;
    if let Some(policy) = layout {
        ensure(
            server.ready().code_placement.as_deref() == Some(policy),
            "placement mode missing at readiness",
        )?;
        demand::placement::initial(&c.code_placement()?, policy, id)?;
    }
    let n = case.plan.operations;
    let mut commits = Vec::new();
    let mut points = Vec::new();
    let start = Instant::now();
    let demand = if let Some(stream) = stream {
        let result = demand::drive(case, history, id, &server, &mut c, stream)?;
        commits = result.commits;
        points = result.points;
        Some(result.observed)
    } else {
        for i in 0..n {
            let tick = Instant::now();
            let receipt = c.commit(&history.writes[n + i])?;
            commits.push(micros(tick));
            ensure(
                receipt.store_id == id
                    && receipt.events == 1
                    && receipt.sequence == (n + i + 1) as u64,
                "unexpected receipt while packing",
            )?;
            points.push(history.point(&mut c, id, n - 1 - i)?);
        }
        None
    };
    let load_us = micros(start);
    let drain = Instant::now();
    let (seal, ext) = loop {
        let s = placement::Status::parse(c.call(json!({"op":"partitions"}))?)?;
        let tier = tier::Status::parse(c.tier()?)?;
        ensure(
            s.store_id == id.0
                && s.head == case.plan.total_commits() as u64
                && tier.store_id == id.0
                && s.options.as_ref() == Some(&case.policy)
                && tier.head == s.head,
            "unexpected packing boundary",
        )?;
        if !s.pending && !tier.pending && s.through == tier.through {
            break (s, tier);
        }
        until(case.deadline.min(drain + Duration::from_secs(120)))?;
    };
    let drain_us = micros(drain);
    let packing = c.packing()?;
    let compaction = c.compaction()?;
    let media = c.tier_code()?;
    let code_layout = layout.map(|_| c.code_placement()).transpose()?;
    let proof = Status::parse(c.tier_reads()?)?;
    let info = c.info()?;
    history.verify(&mut c, id)?;
    let closing = Instant::now();
    case.stop(&mut server, &mut c)?;
    let close_us = micros(closing);
    let catalog_bytes = catalog.join("store.qdb").metadata()?.len();
    let inv = inventory::inspect_placed(
        pool,
        id,
        case.plan.total_commits(),
        layout.unwrap_or("digest"),
    )?;
    let shards = 4 * share(&model::objects(&inv)?);
    ensure(
        info.store_id == id
            && info.events == info.head
            && info.head == seal.head
            && info.logical_payload_bytes == history.payload_bytes()
            && info.stored_frame_bytes == seal.stored_frame_bytes
            && seal.through == inv.transactions
            && seal.partitions == inv.ranges
            && seal.batches == inv.ranges
            && seal.moved_transactions == seal.through
            && seal.packed_frame_bytes == inv.frame_bytes
            && seal.moved_bytes == inv.frame_bytes
            && seal.decoded_bytes == inv.frames.iter().map(|f| u64::from(f.decoded)).sum::<u64>()
            && ext.frame_bytes == inv.frame_bytes
            && ext.file_bytes == inv.object_bytes
            && ext.moves == inv.ranges
            && ext.written_bytes == inv.object_bytes
            && proof.mode == "frame"
            && proof.store_id == id.0
            && proof.head == info.head
            && proof.through == inv.transactions
            && proof.built_ranges == inv.ranges
            && proof.built_transactions == inv.transactions
            && proof.backfill_bytes == 0
            && Some(proof.proof_bytes) == proof_bytes(inv.ranges, inv.transactions)
            && media["store_id"] == json!(id)
            && media["external_through"] == inv.transactions
            && media["external_ranges"] == inv.ranges
            && media["external_bytes"] == inv.object_bytes
            && media["created"] == 4 * inv.ranges
            && media["reused"] == 0
            && media["written_bytes"] == shards
            && media["readback_bytes"] == shards,
        "coded coverage or accounting changed",
    )?;
    Ok(Arm {
        mode,
        inventory: inv,
        seal,
        packing,
        compaction,
        placement: media,
        code_layout,
        proof_bytes: proof.proof_bytes,
        load_us,
        drain_us,
        close_us,
        catalog_bytes,
        commit: summarize("commit", &commits),
        point: summarize("point", &points),
        passes: Vec::new(),
        repairs: Vec::new(),
        prices: Vec::new(),
        assessment: Value::Null,
        demand,
    })
}

fn charge(arm: &Arm) -> Result<u64> {
    let input = arm.compaction["input_bytes"]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid("missing original bytes".into()))?;
    let inv = &arm.inventory;
    let replaced = inv.frames.iter().filter(|f| f.codec >= 2).count() as u64;
    ensure(
        input >= inv.frame_bytes
            && input <= arm.seal.decoded_bytes + 41 * inv.transactions
            && arm.compaction
                == json!({"store_id":arm.seal.store_id,"head":arm.seal.head,"through":inv.transactions,
            "enabled":true,"compact_layout":replaced>0,"batches":inv.ranges,"transactions":inv.transactions,
            "compacted":replaced,"preserved":inv.transactions-replaced,"input_bytes":input,"output_bytes":inv.frame_bytes,
            "saved_bytes":input-inv.frame_bytes}),
        "unreconciled original-frame accounting",
    )?;
    Ok(input)
}

fn compare(arms: &[Arm]) -> Result<Value> {
    let [control, single, linked] = arms else {
        return Err(GoalError::Invalid("incomplete packing comparison".into()));
    };
    for alternative in [single, linked] {
        ensure(
            charge(alternative)? == charge(control)?
                && alternative.seal.decoded_bytes == control.seal.decoded_bytes
                && alternative.seal.stored_frame_bytes - alternative.inventory.frame_bytes
                    == control.seal.stored_frame_bytes - control.inventory.frame_bytes,
            "different input, hot suffix or decoded charges",
        )?;
    }
    let stored = |a: &Arm| {
        a.placement["written_bytes"]
            .as_u64()
            .expect("verified placement")
    };
    let scan = |a: &Arm| a.passes[0].read_bytes;
    let saving = |a: &Arm, b: &Arm| {
        json!({"coded_bytes_saved":stored(a) as i64-stored(b) as i64,
        "allocated_bytes_saved":a.inventory.allocated_bytes as i64-b.inventory.allocated_bytes as i64,
        "point_bytes_added":scan(b) as i64-scan(a) as i64,
        "anchor_reads":b.passes[0].extra_frames})
    };
    Ok(
        json!({"compact_to_independent":saving(control,single),"independent_to_temporal":saving(single,linked),
        "compact_to_temporal":saving(control,linked)}),
    )
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    if matches!(
        cli.command.as_str(),
        "bench-window" | "bench-scrub" | "bench-extent"
    ) {
        return demand::placement::window::run(cli);
    }
    if cli.command == "bench-placement" {
        return demand::placement::run(cli);
    }
    if cli.command == "bench-proof" {
        return demand::proofs::run(cli);
    }
    if cli.command == "bench-demand" {
        return demand::run(cli);
    }
    let budget = limits::Budget::load(cli.flags.get("budget"))?;
    let page = number(cli, "ranges", 32)?;
    let keys = number(cli, "keys", 2)?;
    let shape = cli.flags.get("shape").map_or("revisions", String::as_str);
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    ensure(
        (1..=2 * number(cli, "operations", 128)?.min(256)).contains(&keys),
        "keys must be in 1..=2*operations",
    )?;
    ensure(
        matches!(
            shape,
            "revisions" | "churn" | "shift" | "template" | "printable"
        ),
        "unknown packing shape",
    )?;
    let (mut case, root, _) = configure(cli)?;
    case.plan.clients = 2;
    let history = History::new(case.plan, keys, shape)?;
    let mut arms: Vec<Arm> = Vec::new();
    let result = (|| -> Result<Value> {
        let (id, package) = case.seed_by(|i| history.writes[i].clone())?;
        for mode in ["off", "independent", "temporal"] {
            let catalog = case.restore(mode, &package)?;
            let pool = fresh_work(&root.join(mode))?;
            let mut arm = place(&case, &history, id, &catalog, &pool, mode, None)?;
            history.inspect(
                id,
                &arm,
                arms.first().map_or(&arm.inventory, |r| &r.inventory),
            )?;
            let input = charge(&arm)?;
            let items = model::objects(&arm.inventory)?;
            let trial = Trial {
                case: &case,
                id,
                catalog: &catalog,
                pool: &pool,
                inv: &arm.inventory,
                items: &items,
            };
            (arm.passes, arm.repairs) = measure::exercise(&trial, &history, page, None)?;
            (arm.prices, arm.assessment) =
                measure::price(&trial, input, &arm.passes, &arm.repairs, &budget, None)?;
            arms.push(arm);
        }
        compare(&arms)
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-pack/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"shape":history.shape,"keys":history.keys,"operations":case.plan.operations,
        "seed":case.plan.seed,"payload_bytes":case.plan.payload_bytes,"fingerprint":qoredb_goals::canonical::digest_of(&history.writes)?,
        "partition":case.policy,"ranges":page,"root":root,"arms":arms,"budget":budget,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for a in &arms {
            println!(
                "{} · {} coded B · {} allocated B · {} point B · {} anchors · model: {} B/s shared ({}), {} B/s peak link ({})",
                a.mode,
                a.placement["written_bytes"],
                a.inventory.allocated_bytes,
                a.passes[0].read_bytes,
                a.passes[0].extra_frames,
                a.assessment["required_shared_bps"],
                a.assessment["shared_status"].as_str().unwrap_or_default(),
                a.assessment["required_link_bps"],
                a.assessment["link_status"].as_str().unwrap_or_default()
            );
        }
        if let Err(err) = &result {
            eprintln!("benchmark failure: {err}");
        }
        println!("{status} · generated history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
