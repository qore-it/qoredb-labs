use super::*;

pub(super) struct Request {
    pub slots: [usize; 2],
    pub missing: usize,
    pub offset: u64,
    pub length: u64,
}

pub(super) fn schedule(items: &[Object], inv: &Inventory, mask: u8) -> Result<Vec<Request>> {
    let mut probes = Vec::new();
    for o in items {
        let available: Vec<_> = roles(o)
            .into_iter()
            .enumerate()
            .filter(|&(_, s)| mask & (1 << s) == 0)
            .collect();
        ensure(available.len() >= 2, "unreadable scheduled failure")?;
        let begin = probes.len();
        let mut offset = 0;
        for &(length, _) in &inv.sizes[begin..o.end as usize] {
            probes.push(Request {
                slots: [available[0].1, available[1].1],
                missing: available[1].0 - 1,
                offset,
                length,
            });
            offset += length;
        }
        ensure(
            offset + 80 + 4 * (probes.len() - begin) as u64 == o.bytes,
            "mismatched range geometry",
        )?;
    }
    Ok(probes)
}

impl Pair<'_> {
    pub(super) fn read(&self, mask: u8) -> Result<Value> {
        let control = if mask == 0 {
            self.reference.read_pass(0)?
        } else {
            self.reference.outage(mask)?
        };
        let mut hidden = Vec::new();
        for i in 0..8 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let absent = self.code.join(format!("out-{i}"));
            fs::rename(self.slot(i), &absent)?;
            hidden.push((i, absent));
        }
        let r = self.lookup(mask);
        for (i, dir) in hidden {
            fs::rename(dir, self.slot(i))?;
        }
        Ok(json!({"unavailable_mask":mask,"triple":control,"coded":r?}))
    }

    fn counters(&self, mask: u8, lookups: u64, missing: u64, by_slot: [u64; 8]) -> Value {
        let t = &self.reference;
        json!({"store_id":t.id,"head":t.case.plan.total_commits(),"external_through":t.inv.transactions,
            "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"enabled":true,
            "available_mask":!mask,"shards":4,"shard_reads":2*lookups,"missing":missing,"invalid_lengths":0,
            "pair_checks":lookups,"pair_rejections":0,"verified_reads":lookups,
            "read_bytes":by_slot.iter().sum::<u64>(),"slot_read_bytes":by_slot,
            "created":0,"reused":0,"written_bytes":0,"readback_bytes":0})
    }

    fn lookup(&self, mask: u8) -> Result<Value> {
        let t = &self.reference;
        let case = t.case;
        let name = format!("code-{mask}");
        let options = ServiceOptions {
            max_clients: 4,
            serial: false,
            group_size: 1,
            maintenance: None,
            partition: None,
            tier: Some((
                self.code.to_path_buf(),
                Tier {
                    interval_ms: 25,
                    paused: true,
                },
            )),
            tier_read: Some("frame".into()),
            tier_cache_bytes: None,
        };
        let mut server = Service::start_code(
            case.bin.path(),
            self.catalog,
            &case.sockets.socket(&name)?,
            options,
            false,
            &case.dir.join(format!("{name}.log")),
            case.deadline,
        )?;
        let mut c = Connection::connect(server.socket(), case.deadline)?;
        let cut = c.pin(Some(t.inv.transactions))?;
        let mut cost = Status::parse(c.tier_reads()?)?;
        ensure(
            server.ready().store_id == t.id
                && cut.store_id == t.id
                && cut.branch == "main"
                && cut.branch_id == t.id
                && cut.sequence == t.inv.transactions
                && cost.through == t.inv.transactions
                && cost.frame_reads == 0
                && cost.whole_reads == 0
                && c.tier_code()? == self.counters(mask, 0, 0, [0; 8]),
            "degraded coded open changed the cut, placement or costs",
        )?;
        let mut timings = Vec::new();
        let mut by_slot = [0; 8];
        let mut missing = 0;
        let plan = case.plan;
        let probes = schedule(t.items, t.inv, mask)?;
        for (i, r) in probes.into_iter().enumerate().rev() {
            let (ns, op) = (i / plan.operations, i % plan.operations);
            let key = plan.entity(ns, op);
            let start = Instant::now();
            let answer = c.point(&cut, &key)?;
            timings.push(micros(start));
            ensure(
                answer.is_some_and(|v| {
                    matches_point(&v, t.id, i as u64 + 1, &key, &plan.payload(ns, op))
                }),
                "coded point differs from the generated transaction",
            )?;
            let after = Status::parse(c.tier_reads()?)?;
            check_delta(&cost, &after, (1, r.length, 0, 0))?;
            cost = after;
            let n = (r.offset + r.length).div_ceil(2) - r.offset / 2;
            for slot in r.slots {
                by_slot[slot] += n;
            }
            missing += r.missing as u64;
            ensure(
                c.tier_code()? == self.counters(mask, timings.len() as u64, missing, by_slot),
                "coded point charged the wrong shards or attempts",
            )?;
        }
        let bill = c.tier_code()?;
        let retry = c.commit(&plan.commit(0, 0))?;
        ensure(
            retry.store_id == t.id && retry.sequence == 1 && retry.events == 1,
            "coded retry lost its position",
        )?;
        case.history(&mut c, t.id, 0, 0)?;
        let replay = Status::parse(c.tier_reads()?)?;
        let final_cost = c.tier_code()?;
        ensure(
            replay.durable() == cost.durable()
                && replay.frame_reads == cost.frame_reads + 1
                && replay.whole_bytes >= 2 * t.inv.object_bytes
                && final_cost["verified_reads"] == replay.frame_reads + replay.whole_reads
                && final_cost["shard_reads"] == 2 * (replay.frame_reads + replay.whole_reads)
                && final_cost["pair_rejections"] == 0,
            "coded replay or retry bypassed verification",
        )?;
        case.stop(&mut server, &mut c)?;
        Ok(
            json!({"points":summarize("point",&timings),"counters":bill,"after_replay":final_cost,
            "replay_bytes":replay.whole_bytes}),
        )
    }
}
