//! Compare the same compact ranges on triples and four coded groups.
use super::*;
mod budget;
pub(crate) mod packing;
mod reads;
mod recovery;
use qoredb_goals::GoalError;
use recovery::Rebuild;

struct Pair<'a> {
    reference: Trial<'a>,
    catalog: &'a Path,
    code: &'a Path,
}

#[derive(Serialize)]
struct Publication {
    load: layout::Load,
    compact: Value,
    media: Value,
    proof_bytes: u64,
    catalog_bytes: u64,
    catalog_allocated_bytes: u64,
    close_us: u64,
}

fn publish(
    case: &Case<Partition>,
    id: StoreId,
    catalog: &Path,
    dir: &Path,
    coded: bool,
) -> Result<Publication> {
    let (mut server, mut c) = layout::launch(case, catalog, dir, true, coded)?;
    let load = layout::drive(case, id, &mut c)?;
    let compact = c.compaction()?;
    let media = if coded {
        c.tier_code()?
    } else {
        c.tier_pool()?
    };
    let proof = Status::parse(c.tier_reads()?)?;
    let s = &load.seal;
    let ext = &load.external;
    let info = case.history(&mut c, id, s.through, s.decoded_bytes)?;
    ensure(
        s.through == ext.through
            && s.partitions == ext.partitions
            && s.partitions == s.batches
            && s.through == s.moved_transactions
            && s.packed_frame_bytes == s.moved_bytes
            && s.stored_frame_bytes == info.stored_frame_bytes
            && s.packed_frame_bytes == ext.frame_bytes
            && ext.moves == ext.partitions
            && ext.reused_bytes == 0
            && ext.written_bytes == ext.file_bytes
            && proof.store_id == id.0
            && proof.head == s.head
            && proof.mode == "frame"
            && proof.through == s.through
            && proof.built_ranges == s.partitions
            && proof.built_transactions == s.through
            && proof.backfill_bytes == 0
            && Some(proof.proof_bytes) == proof_bytes(s.partitions, s.through),
        "placement, proof and replay disagree",
    )?;
    let start = Instant::now();
    case.stop(&mut server, &mut c)?;
    let close_us = micros(start);
    let file = catalog.join("store.qdb").metadata()?;
    Ok(Publication {
        load,
        compact,
        media,
        proof_bytes: proof.proof_bytes,
        catalog_bytes: file.len(),
        catalog_allocated_bytes: file.blocks() * 512,
        close_us,
    })
}

fn roles(object: &Object) -> [usize; 4] {
    if let Some(assigned) = object.code_slots {
        return assigned;
    }
    let high = usize::from_str_radix(&object.name[..2], 16).expect("verified name");
    let low = usize::from_str_radix(&object.name[2..4], 16).expect("verified name");
    std::array::from_fn(|i| {
        let group = (high + i) % 4;
        2 * group + ((low >> group) & 1)
    })
}

fn name(o: &Object) -> String {
    format!("{}.q42", &o.name[..64])
}

fn encode(body: &[u8]) -> [Vec<u8>; 4] {
    let mut shards = std::array::from_fn(|_| Vec::with_capacity(body.len().div_ceil(2)));
    for stripe in body.chunks(2) {
        let a = stripe[0];
        let b = stripe.get(1).copied().unwrap_or_default();
        let double = u16::from(b) * 2;
        let reduced = if double >= 256 {
            double ^ 0x11d
        } else {
            double
        };
        for (shard, byte) in shards.iter_mut().zip([a, b, a ^ b, a ^ (reduced as u8)]) {
            shard.push(byte);
        }
    }
    shards
}

impl Pair<'_> {
    fn slot(&self, i: usize) -> PathBuf {
        self.code.join(format!("slot-{i}"))
    }

    fn inventory(&self) -> Result<[u64; 8]> {
        let mut allocated = [0; 8];
        for (slot, cost) in allocated.iter_mut().enumerate() {
            let path = self.slot(slot);
            ensure(
                path.symlink_metadata()?.is_dir(),
                "expected a real coded slot directory",
            )?;
            let mut count = 0;
            for entry in fs::read_dir(path)? {
                let meta = entry?.path().symlink_metadata()?;
                ensure(
                    meta.is_file() && meta.nlink() == 1 && meta.len() <= 5 * 1024 * 1024,
                    "unsafe or oversized coded file",
                )?;
                *cost += meta.blocks() * 512;
                count += 1;
            }
            ensure(
                count
                    == self
                        .reference
                        .items
                        .iter()
                        .filter(|o| roles(o).contains(&slot))
                        .count(),
                "coded slot inventory differs",
            )?;
        }
        for item in self.reference.items {
            let source = self.reference.slot(item.slots[0]).join(&item.name);
            let raw = fs::read(source)?;
            ensure(
                raw.len() as u64 == item.bytes
                    && qoredb_goals::canonical::sha256_hex(&raw) == item.name[..64],
                "the matched full object changed",
            )?;
            for (slot, shard) in roles(item).into_iter().zip(encode(&raw)) {
                let path = self.slot(slot).join(name(item));
                ensure(
                    fs::read(path)? == shard,
                    "coded bytes differ from independent encoder",
                )?;
            }
        }
        Ok(allocated)
    }

    fn check(&self, before: &Publication, after: &Publication) -> Result<()> {
        let t = &self.reference;
        let inv = t.inv;
        let seal = &before.load.seal;
        let h = share(t.items);
        ensure(
            seal.same_layout(&after.load.seal)
                && seal.through == inv.transactions
                && seal.partitions == inv.ranges
                && seal.packed_frame_bytes == inv.frame_bytes
                && seal.decoded_bytes == after.load.seal.decoded_bytes
                && seal.decoded_bytes
                    == inv.frames.iter().map(|f| u64::from(f.decoded)).sum::<u64>()
                && before.compact == after.compact
                && before.proof_bytes == after.proof_bytes,
            "the two placements changed the logical or sealed history",
        )?;
        let plan = t.case.plan;
        for (i, f) in inv.frames.iter().enumerate() {
            let (ns, op) = (i / plan.operations, i % plan.operations);
            let seq = i + 1;
            let canonical = json!({"store_id":t.id,"sequence":seq,"request_id":plan.request_id(ns,op),
                "events":[{"id":{"transaction":seq,"ordinal":0},"entity":plan.entity(ns,op),
                    "event_time":null,"predecessor":null,"prior_live":null,
                    "operation":{"kind":"put","payload":plan.payload(ns,op)}}]});
            let (len, hash) = layout::binary(plan, t.id, i, f.decoded);
            ensure(
                f.codec == 2
                    && f.digest == hash
                    && inv.sizes[i].0 == len
                    && f.decoded as usize == serde_json::to_vec(&canonical)?.len(),
                "unexpected sealed input to coding",
            )?;
        }
        let input = before.compact["input_bytes"]
            .as_u64()
            .ok_or_else(|| GoalError::Invalid("missing input cost".into()))?;
        ensure(
            input > inv.frame_bytes
                && input <= seal.decoded_bytes + 41 * inv.transactions
                && before.compact
                    == json!({"store_id":t.id,"head":plan.total_commits(),
            "through":inv.transactions,"enabled":true,"compact_layout":true,"batches":inv.ranges,
            "transactions":inv.transactions,"compacted":inv.transactions,"preserved":0,
            "input_bytes":input,"output_bytes":inv.frame_bytes,"saved_bytes":input-inv.frame_bytes}),
            "compact publication disagrees with the inventory",
        )?;
        for (coded, arm, writes, bytes) in [
            (false, before, 3 * inv.ranges, 3 * inv.object_bytes),
            (true, after, 4 * inv.ranges, 4 * h),
        ] {
            let m = &arm.media;
            ensure(
                m["store_id"] == json!(t.id)
                    && m["head"] == seal.head
                    && m["external_through"] == inv.transactions
                    && m["external_ranges"] == inv.ranges
                    && m["external_bytes"] == inv.object_bytes
                    && m["enabled"] == true
                    && m["available_mask"] == 255
                    && m["created"] == writes
                    && m["reused"] == 0
                    && m["written_bytes"] == bytes
                    && m["readback_bytes"] == bytes
                    && if coded {
                        m["shards"] == 4
                    } else {
                        m["replicas"] == 3
                    },
                "physical publication undercharged",
            )?;
        }
        Ok(())
    }
}

fn share(items: &[Object]) -> u64 {
    items.iter().map(|o| o.bytes.div_ceil(2)).sum()
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let page = number(cli, "ranges", 32)?;
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    let (mut case, root, _) = configure(cli)?;
    case.plan.clients = 2;
    let mut arms = Vec::new();
    let mut passes = Vec::new();
    let mut rebuilds = Vec::new();
    let result = (|| -> Result<Value> {
        let (id, package) = case.seed()?;
        let control = case.restore("triples", &package)?;
        let catalog = case.restore("coded", &package)?;
        let pool = fresh_work(&root.join("triples"))?;
        let code = fresh_work(&root.join("coded"))?;
        arms.push(publish(&case, id, &control, &pool, false)?);
        let inv = inventory::inspect_pool(&pool, id, case.plan.total_commits())?;
        let items = model::objects(&inv)?;
        let pair = Pair {
            reference: Trial {
                case: &case,
                id,
                catalog: &control,
                pool: &pool,
                inv: &inv,
                items: &items,
            },
            catalog: &catalog,
            code: &code,
        };
        let triple_alloc = pair.reference.inventory()?;
        arms.push(publish(&case, id, &catalog, &code, true)?);
        let code_alloc = pair.inventory()?;
        pair.check(&arms[0], &arms[1])?;
        passes.push(pair.read(0)?);
        for mask in model::outages() {
            passes.push(pair.read(mask)?);
        }
        pair.reference.inventory()?;
        pair.inventory()?;
        for group in 0..4 {
            for withheld in (0..4).filter(|&i| i != group) {
                rebuilds.push(pair.rebuild(group, withheld, page)?);
            }
        }
        passes.push(pair.read(0)?);
        let costs = budget::price(&pair, &arms[0], &rebuilds, &passes)?;
        Ok(
            json!({"inventory":inv,"objects":items,"logical_payload_bytes":inv.transactions*case.plan.payload_bytes as u64,
            "triple_bytes":3*inv.object_bytes,"coded_bytes":4*share(&items),"one_group_bytes":share(&items),
            "triple_allocated":triple_alloc,"coded_allocated":code_alloc,"costs":costs}),
        )
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-code/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"workload":case.plan.row(),"partition":case.policy,"ranges":page,
        "root":root,"triple":arms.first(),"coded":arms.get(1),"passes":passes,"rebuilds":rebuilds,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        match &result {
            Ok(r) => {
                println!(
                    "{} ranges · triples {} B → coded {} B · 6 paired outages · 12 ordered repairs per layout",
                    r["inventory"]["ranges"], r["triple_bytes"], r["coded_bytes"]
                );
                for kind in ["triple", "coded"] {
                    let p = &r["costs"][kind][0];
                    println!(
                        "{kind} · 2 PB model: {} B/s shared, {} B/s on replacement channel if separate, peak donor link {} B/s",
                        p["shared_bps"], p["target_bps"], p["link_bps"]
                    );
                }
            }
            Err(e) => eprintln!("benchmark failure: {e}"),
        }
        println!("{status} · generated local history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
