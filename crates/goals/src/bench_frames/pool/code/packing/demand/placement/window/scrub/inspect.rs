use super::*;

pub(super) fn count(v: &Value, key: &str) -> Result<u64> {
    v.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| GoalError::Invalid(format!("missing scrub count {key}")))
}

pub(super) struct Check<'a> {
    pub t: &'a Trial<'a>,
    pub loss: Outage,
    pub interval_ms: u64,
    pub marker: u64,
    pub already_rebuilt: bool,
}

impl Check<'_> {
    fn work(&self, v: &Value, n: usize, returned: bool) -> Result<()> {
        let mut members = [Member::default(); 8];
        let mut bytes = 0;
        let inv = self.t.inv;
        let units = inventory::extents::units(inv);
        let mut written = std::collections::BTreeSet::new();
        if n > 0 && n < units.len() {
            ensure(units[n - 1] != units[n], "scrub stopped inside an extent")?;
        }
        for (index, o) in self.t.items[..n].iter().enumerate() {
            let slots = roles(o);
            let helper = slots
                .into_iter()
                .find(|s| s / 2 != self.loss.held)
                .expect("three helpers");
            let h = o.bytes.div_ceil(2);
            bytes += h;
            for s in slots {
                let held = s / 2 == self.loss.held;
                if (!returned && held) || (returned && !held && s != helper) {
                    continue;
                }
                let m = &mut members[s];
                m.checked += 1;
                if !returned && !self.already_rebuilt && s / 2 == self.loss.group {
                    m.missing += 1;
                    m.created += u64::from(written.insert((units[index], s)));
                    m.written_bytes += h;
                    m.readback_bytes += h;
                } else {
                    m.read_bytes += h;
                }
            }
        }
        let total = count(v, "work_us")?;
        let maximum = count(v, "max_work_us")?;
        let markers = u64::from(n > 0) + u64::from(n == self.t.items.len());
        let record = oracle::PROOF + if inv.extent_counts.is_empty() { 0 } else { 76 };
        let wanted = json!({"scanned_ranges":n,"shard_bytes":bytes,"record_bytes":record*n as u64,
            "route_bytes":(268+self.marker)*markers,"pair_checks":n,"pair_rejections":0,"members":members,
            "work_us":total,"max_work_us":maximum});
        ensure(
            maximum <= total
                && u128::from(total) <= n as u128 * u128::from(maximum)
                && *v == wanted,
            "scrub reads, canonical checks, replacement or marker work differ from the assigned roles",
        )
    }

    pub fn sample(&self, v: &Value, head: u64, returned: bool) -> Result<bool> {
        let t = self.t;
        let phase = v["phase"].as_str().unwrap_or("");
        let done = if returned {
            phase == "complete"
        } else {
            phase == "waiting"
        };
        let valid = done || phase == if returned { "returning" } else { "scanning" };
        let n = count(v, "ranges")?;
        ensure(
            valid && n <= t.inv.ranges && done == (n == t.inv.ranges),
            "early completion or incorrect scrub phase",
        )?;
        let through = if n == 0 {
            0
        } else {
            t.items[n as usize - 1].end
        };
        let full = returned && done;
        self.work(
            &v["work"],
            if returned { t.items.len() } else { n as usize },
            false,
        )?;
        self.work(
            &v["return_work"],
            if returned { n as usize } else { 0 },
            true,
        )?;
        let expected = json!({"store_id":t.id,"head":head,"external_through":t.inv.transactions,
            "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"interval_ms":self.interval_ms,
            "phase":phase,"held_group":self.loss.held,"target_through":t.inv.transactions,
            "target_ranges":t.inv.ranges,"through":through,"ranges":n,"passes":u64::from(full),
            "verified_through":if full{through}else{0},"verified_ranges":if full{n}else{0},
            "work":v["work"],"return_work":v["return_work"]});
        ensure(
            *v == expected,
            "scrub marked a different target or credited an unchecked group",
        )?;
        Ok(done)
    }

    pub fn wait(
        &self,
        c: &mut Connection,
        head: u64,
        returned: bool,
        first: Value,
    ) -> Result<Value> {
        let deadline = self
            .t
            .case
            .deadline
            .min(Instant::now() + Duration::from_secs(120));
        let mut state = first;
        let mut prior = 0;
        loop {
            let n = count(&state, "ranges")?;
            ensure(n >= prior, "scrub rewound within a pass")?;
            if self.sample(&state, head, returned)? {
                return Ok(state);
            }
            prior = n;
            until(deadline)?;
            state = c.code_scrub()?;
        }
    }

    pub fn foreground(&self, c: &mut Connection) -> Result<()> {
        let mask = !(3u8 << (self.loss.held * 2));
        let code = c.tier_code()?;
        ensure(
            code["available_mask"] == mask
                && code["external_through"] == self.t.inv.transactions
                && ["created", "reused", "written_bytes", "readback_bytes"]
                    .iter()
                    .all(|&k| code[k] == 0),
            "scrub changed foreground membership or charged a transfer",
        )
    }
}
