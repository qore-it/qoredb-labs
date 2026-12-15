//! One immutable history, all paired outages, and actual selective rebuilds.
use super::*;
use model::Object;
pub(crate) mod code;
pub(crate) mod layout;
mod model;
mod recovery;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "operations",
    "partition-rows",
    "payload-bytes",
    "ranges",
];

struct Trial<'a> {
    case: &'a Case<Partition>,
    catalog: &'a Path,
    id: StoreId,
    pool: &'a Path,
    inv: &'a Inventory,
    items: &'a [Object],
}

impl Trial<'_> {
    fn slot(&self, index: usize) -> PathBuf {
        self.pool.join(format!("slot-{index}"))
    }

    fn start(&self, name: &str, place: bool) -> Result<(Service, Connection)> {
        let case = self.case;
        let options = ServiceOptions {
            serial: false,
            group_size: 1,
            max_clients: 4,
            maintenance: None,
            partition: place.then(|| case.policy.clone()),
            tier: Some((
                self.pool.to_owned(),
                Tier {
                    interval_ms: if place { 1 } else { 25 },
                    paused: !place,
                },
            )),
            tier_read: Some("frame".into()),
            tier_cache_bytes: None,
        };
        let service = Service::start_pool(
            case.bin.path(),
            self.catalog,
            &case.sockets.socket(name)?,
            options,
            &case.dir.join(format!("{name}.log")),
            case.deadline,
        )?;
        ensure(
            service.ready().store_id == self.id && service.ready().tier_pool == Some(true),
            "pool readiness changed identity or omitted the requested binding",
        )?;
        let connection = Connection::connect(service.socket(), case.deadline)?;
        Ok((service, connection))
    }

    fn expected(&self, mask: u8) -> Value {
        json!({"store_id":self.id,"head":self.case.plan.total_commits(),"external_through":self.inv.transactions,
            "external_ranges":self.inv.ranges,"external_bytes":self.inv.object_bytes,"enabled":true,
            "available_mask":!mask,"replicas":3,"read_attempts":0,"verified_reads":0,"missing":0,
            "corrupt":0,"failovers":0,"read_bytes":0,"rejected_bytes":0,"created":0,"reused":0,
            "written_bytes":0,"readback_bytes":0})
    }

    fn distribute(&self) -> Result<Value> {
        for i in 0..8 {
            fs::create_dir(self.slot(i))?;
        }
        let begin = Instant::now();
        let (mut server, mut c) = self.start("distribute", true)?;
        let deadline = self.case.deadline.min(begin + Duration::from_secs(120));
        let all = loop {
            let tier = tier::Status::parse(c.tier()?)?;
            ensure(
                tier.store_id == self.id.0
                    && tier.head == self.case.plan.operations as u64
                    && tier.through <= self.inv.transactions,
                "pool transferred a different seed",
            )?;
            if tier.through == self.inv.transactions && !tier.pending {
                break tier;
            }
            until(deadline)?;
        };
        let elapsed = micros(begin);
        let reads = Status::parse(c.tier_reads()?)?;
        let pool = c.tier_pool()?;
        let mut expected = self.expected(0);
        expected["created"] = json!(3 * self.inv.ranges);
        expected["written_bytes"] = json!(3 * self.inv.object_bytes);
        expected["readback_bytes"] = expected["written_bytes"].clone();
        ensure(
            pool == expected
                && all.moves == self.inv.ranges
                && all.written_bytes == self.inv.object_bytes
                && all.file_bytes == self.inv.object_bytes
                && reads.mode == "frame"
                && reads.through == self.inv.transactions
                && reads.backfill_bytes == 0
                && reads.built_ranges == self.inv.ranges,
            "placement did not publish exactly three verified copies per range",
        )?;
        self.case.stop(&mut server, &mut c)?;
        let allocated = self.inventory()?;
        Ok(
            json!({"elapsed_us":elapsed,"pool":pool,"tier":all,"proofs":reads,"allocated_bytes":allocated}),
        )
    }

    fn read_pass(&self, mask: u8) -> Result<Value> {
        let (mut server, mut c) = self.start(&format!("read-{mask}"), false)?;
        let pin = c.pin(Some(self.inv.transactions))?;
        ensure(
            pin.store_id == self.id
                && pin.branch_id == self.id
                && pin.branch == "main"
                && pin.sequence == self.inv.transactions,
            "degraded cut changed",
        )?;
        let mut expected = self.expected(mask);
        ensure(
            c.tier_pool()? == expected,
            "degraded open charged startup or reported the wrong slots",
        )?;
        let mut before = Status::parse(c.tier_reads()?)?;
        ensure(
            before.through == self.inv.transactions
                && before.frame_reads == 0
                && before.whole_reads == 0,
            "pool did not start with the full proof prefix",
        )?;
        let mut latency = Vec::new();
        let mut missing = 0u64;
        let mut failovers = 0u64;
        let mut served = [0u64; 8];
        let mut index = self.items.len() - 1;
        for i in (0..self.inv.sizes.len()).rev() {
            let plan = self.case.plan;
            let (namespace, op) = (i / plan.operations, i % plan.operations);
            let key = plan.entity(namespace, op);
            let start = Instant::now();
            let version = c.point(&pin, &key)?;
            latency.push(micros(start));
            ensure(
                version.is_some_and(|v| {
                    matches_point(
                        &v,
                        self.id,
                        i as u64 + 1,
                        &key,
                        &plan.payload(namespace, op),
                    )
                }),
                "pool answer differs from original point",
            )?;
            while index > 0 && self.items[index - 1].end > i as u64 {
                index -= 1;
            }
            let slots = self.items[index].slots;
            let selected = slots
                .iter()
                .position(|&s| mask & (1 << s) == 0)
                .expect("pair invariant");
            missing += selected as u64;
            failovers += u64::from(selected > 0);
            let bytes = self.inv.sizes[i].0;
            served[slots[selected]] += bytes;
            let after = Status::parse(c.tier_reads()?)?;
            check_delta(&before, &after, (1, bytes, 0, 0))?;
            before = after;
        }
        expected["read_attempts"] = json!(self.inv.transactions + missing);
        expected["verified_reads"] = json!(self.inv.transactions);
        expected["missing"] = json!(missing);
        expected["failovers"] = json!(failovers);
        expected["read_bytes"] = json!(self.inv.frame_bytes);
        let pool = c.tier_pool()?;
        ensure(
            pool == expected,
            "degraded attempts, failovers or read bytes disagree with the placement",
        )?;
        let retry = c.commit(&self.case.plan.commit(0, 0))?;
        ensure(
            retry.store_id == self.id && retry.sequence == 1 && retry.events == 1,
            "lost exact retry",
        )?;
        self.case.history(&mut c, self.id, 0, 0)?;
        let after = Status::parse(c.tier_reads()?)?;
        ensure(
            after.durable() == before.durable()
                && after.frame_reads == before.frame_reads + 1
                && after.whole_bytes >= 2 * self.inv.object_bytes,
            "pool replay skipped whole-object verification",
        )?;
        self.case.stop(&mut server, &mut c)?;
        Ok(
            json!({"unavailable_mask":mask,"points":summarize("point",&latency),
            "counters":pool,"expected_member_bytes":served,"replay_bytes":after.whole_bytes}),
        )
    }

    fn outage(&self, mask: u8) -> Result<Value> {
        for i in 0..8 {
            if mask & (1 << i) != 0 {
                fs::rename(self.slot(i), self.pool.join(format!("absent-{i}")))?;
            }
        }
        let result = self.read_pass(mask);
        for i in 0..8 {
            if mask & (1 << i) != 0 {
                fs::rename(self.pool.join(format!("absent-{i}")), self.slot(i))?;
            }
        }
        result
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let page = number(cli, "ranges", 64)?;
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    let (case, pool, _) = configure(cli)?;
    let source = fresh_work(&case.dir.join("legacy"))?;
    let mut setup = None;
    let mut control = None;
    let mut placed = None;
    let mut prices = None;
    let mut reads = Vec::new();
    let mut rebuilds = Vec::new();
    let mut items = Vec::new();
    let result = (|| -> Result<()> {
        let (id, package) = case.seed()?;
        let catalog = case.restore("distributed", &package)?;
        let study = Study {
            case: &case,
            id,
            objects: source.clone(),
        };
        let inv = &setup.insert(study.setup()?).inventory;
        items = model::objects(inv)?;
        prices = Some(model::price(
            &items,
            inv.transactions * case.plan.payload_bytes as u64,
        ));
        let trial = Trial {
            case: &case,
            catalog: &catalog,
            id,
            pool: &pool,
            inv,
            items: &items,
        };
        let single = study.measure(1, "frame", inv)?;
        control = Some(json!({"points":single,"replacement":study.full_copy_control(inv,page)?}));
        placed = Some(trial.distribute()?);
        reads.push(trial.read_pass(0)?);
        for mask in model::outages() {
            reads.push(trial.outage(mask)?);
        }
        trial.inventory()?;
        for member in 0..8 {
            rebuilds.push(trial.rebuild(member, page, false)?);
        }
        reads.push(trial.read_pass(0)?);
        ensure(
            inventory::inspect(&source, id, case.plan.operations)? == *inv,
            "reference tier changed",
        )
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let summary = result.is_ok().then_some(prices).flatten();
    let report = json!({"schema":"qoredb-goals/bench-pool/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"workload":case.plan.row(),"partition":case.policy,"ranges":page,
        "pool":pool,"setup":setup,"control":control,"placement":placed,"objects":items,
        "read_passes":reads,"rebuilds":rebuilds,"model":summary,"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        if let Some(model) = summary {
            let row = &model["pool"];
            println!(
                "3 copies · {} B retained · largest member {} B / pair {} B · 6 paired losses verified",
                row["retained_bytes"], row["largest_member_bytes"], row["largest_pair_bytes"]
            );
            println!(
                "2 PB raw model · {} B/s one member · {} B/s one pair · {} B/s available",
                row["one_member"][0]["required_bps"],
                row["one_pair"][0]["required_bps"],
                row["one_member"][0]["usable_bps"]
            );
            println!(
                "2 PB at observed object sizes · {} B/s one member · {} B/s busiest donor link",
                row["encoded_member"][0]["required_bps"],
                model["busiest_encoded_link"][0]["required_bps"]
            );
        }
        if let Err(e) = &result {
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
