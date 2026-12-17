use super::*;

impl Study<'_> {
    fn alerts(&self) -> impl Iterator<Item = Loss> + '_ {
        (0..4).map(|target| Loss {
            target,
            held: (target + 1) % 4,
            mask: 1 << (target % self.lanes),
        })
    }

    pub(super) fn discover(&self, prior: &Value) -> Result<Value> {
        let a = &self.trial.arm;
        let (build, probe) = self.setup()?;
        let mut incidents = Vec::new();
        for loss in self.alerts() {
            self.lose(loss)?;
            self.call(
                &a.db,
                "priority",
                &[1 << loss.held],
                Some("invalid cell priority"),
            )?;
            let first = self.call(&a.db, "priority", &[0], None)?;
            let mask = number(&first["priority"]["survey"], "priority")?;
            ensure(mask == 1 << loss.target, "device loss was not prioritized")?;
            let restarted = self.call(&a.db, "priority", &[mask as usize], None)?;
            let forgotten = self.call(&a.db, "priority", &[0], None)?;
            self.detach(loss.held, true)?;
            self.verify_files()?;
            let back = self.call(&a.db, "return", &[loss.held], None)?;
            incidents.push(json!({"mask":loss.mask,"first":first,"restart":restarted,"forgotten":forgotten,"back":back}));
        }
        let last = self.call(&a.db, "probe", &[], None)?;
        let allocated = self.verify_files()?;
        let pricing = price::assess(
            prior,
            self.lanes,
            &self.expected,
            allocated,
            self.files.len() as u64,
        )?;
        Ok(
            json!({"lanes":self.lanes,"build":build,"probe":probe,"final":last,"incidents":incidents,
            "modeled_losses":self.expected.len(),"unavailable_hint_refused":true,
            "allocated_bytes":allocated,"pricing":pricing}),
        )
    }

    fn survey(&self, loss: Loss, hint: u8) -> Value {
        let g = &self.trial.geometry;
        let mut sampled = [0u8; 4];
        let mut absent = [0u8; 4];
        let mut checked = 0;
        for (slot, &len) in g.hashes[0][..8].iter().enumerate() {
            let group = slot / 2;
            if group == loss.held {
                continue;
            }
            let parts = len.min(self.lanes as u64);
            checked += parts;
            sampled[group] |= ((1u16 << parts) - 1) as u8;
            if group == loss.target {
                absent[group] = sampled[group] & loss.mask;
            }
        }
        let priority = if loss.mask == 0 {
            hint
        } else {
            hint | (1 << loss.target)
        };
        json!({"through":g.ends[0],"checked_parts":checked,"sampled":sampled,"missing":absent,
            "wrong_length":[0,0,0,0],"unavailable":1<<loss.held,"hint":hint,"priority":priority,
            "route_bytes":g.routes[0],"witness_bytes":g.witnesses[0],"verified_ranges":0})
    }

    fn check_priority(&self, v: &Value, loss: Loss, hint: u8) -> Result<()> {
        self.opened(
            v,
            "priority",
            Some(loss.held),
            (loss.mask > 0).then_some(loss),
        )?;
        let survey = self.survey(loss, hint);
        let pending = 15u64 ^ (1 << loss.held);
        let priority = number(&survey, "priority")?;
        let urgent = &v["priority"];
        let pass = &v["pass"];
        let limit = number(v, "pass_us")?;
        let early = number(v, "priority_us")?;
        ensure(
            early <= limit
                && limit <= number(v, "elapsed_us")?
                && [urgent, pass].iter().all(|p| {
                    p["pass"] == 1 && p["unavailable"] == 1 << loss.held && p["survey"] == survey
                })
                && urgent["pending"] == pending ^ priority
                && pass["pending"] == 0,
            "survey, priority debt or pass timing changed",
        )?;
        let rows = pass["groups"]
            .as_array()
            .filter(|r| r.len() == 3)
            .ok_or_else(|| invalid("missing attached group"))?;
        let count = priority.count_ones() as usize;
        ensure(
            urgent["groups"] == json!(&rows[..count]),
            "priority receipt includes unchecked work",
        )?;
        let mut order: Vec<_> = (0..4).filter(|&s| s != loss.held).collect();
        order.sort_by_key(|s| priority & (1 << s) == 0);
        let mut elapsed = 0u64;
        for (i, (t, row)) in order.into_iter().zip(rows).enumerate() {
            let c = Loss {
                target: t,
                held: loss.held,
                mask: if t == loss.target { loss.mask } else { 0 },
            };
            self.check_run(row, c, limit, false, false)?;
            elapsed = elapsed
                .checked_add(number(row, "elapsed_us")?)
                .ok_or_else(|| invalid("pass time overflow"))?;
            ensure(
                elapsed <= if i < count { early } else { limit },
                "sweep outlasted its receipt",
            )?;
        }
        let g = &self.trial.geometry;
        ensure(
            v["directory"]
                == json!({"root_bytes":geometry::ROOT,"route_reads":3*g.ends.len()+1,
            "witness_reads":3*g.ends.len()+1,"route_bytes":3*g.total_routes()+g.routes[0],
            "witness_bytes":3*g.total_witnesses()+g.witnesses[0]}),
            "missing survey or verification charges",
        )
    }

    pub(super) fn check_discovery(&self, v: &Value, prior: &Value) -> Result<()> {
        self.check_build(&v["build"])?;
        self.check_probe(&v["probe"])?;
        self.check_probe(&v["final"])?;
        ensure(
            v["lanes"] == self.lanes
                && v["modeled_losses"] == self.expected.len()
                && v["unavailable_hint_refused"] == true,
            "wrong priority series",
        )?;
        let rows = v["incidents"]
            .as_array()
            .filter(|r| r.len() == 4)
            .ok_or_else(|| invalid("missing priority incidents"))?;
        for (loss, r) in self.alerts().zip(rows) {
            ensure(r["mask"] == loss.mask, "changed discovery event")?;
            self.check_priority(&r["first"], loss, 0)?;
            let restored = Loss { mask: 0, ..loss };
            self.check_priority(&r["restart"], restored, 1 << loss.target)?;
            self.check_priority(&r["forgotten"], restored, 0)?;
            let back = &r["back"];
            self.opened(back, "return", None, None)?;
            let g = &self.trial.geometry;
            verify::bill(
                &self.trial.arm,
                &back["return"],
                loss.held,
                None,
                0..g.ends.len(),
                Target::Intact,
            )?;
            ensure(
                back["directory"] == g.count(0..g.ends.len(), 0)
                    && number(&back["return"], "elapsed_us")? <= number(back, "elapsed_us")?,
                "handback missing or out of order",
            )?;
        }
        let allocated = self.verify_files()?;
        ensure(
            v["allocated_bytes"] == allocated
                && v["pricing"]
                    == price::assess(
                        prior,
                        self.lanes,
                        &self.expected,
                        allocated,
                        self.files.len() as u64,
                    )?,
            "different priority footprint or prices",
        )
    }
}
