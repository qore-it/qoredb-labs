use super::*;

/// A failed lane can be encountered after earlier lanes of the same role.
pub(super) fn cold_parts(
    a: &Arm<'_>,
    lanes: usize,
    held: Option<usize>,
    loss: Option<Loss>,
) -> Result<Value> {
    let plan = &a.plan;
    let mut bytes = [0u64; 8];
    let mut reads = 0;
    for i in [0, plan.roles.len() - 1] {
        let start = if i == 0 {
            0
        } else {
            plan.roles.len() - plan.counts.last().expect("extent")
        };
        let mut taken = 0;
        for &slot in &plan.roles[i] {
            if Some(slot / 2) == held {
                continue;
            }
            let offset = (start..i)
                .filter(|&j| plan.roles[j].contains(&slot))
                .map(|j| plan.objects[j].length.div_ceil(2))
                .sum::<u64>();
            let size = plan.objects[i].length.div_ceil(2);
            ensure(
                size >= lanes as u64,
                "boundary too small for failure schedule",
            )?;
            let mut hit = true;
            for (lane, total) in bytes.iter_mut().enumerate().take(lanes) {
                if loss.is_some_and(|c| c.target == slot / 2 && c.mask & (1 << lane) != 0) {
                    hit = false;
                    break;
                }
                let count = |end: u64| end.saturating_sub(lane as u64).div_ceil(lanes as u64);
                *total += count(offset + size) - count(offset);
                reads += 1;
            }
            taken += usize::from(hit);
            if taken == 2 {
                break;
            }
        }
        ensure(taken == 2, "incomplete cell opening")?;
    }
    Ok(json!({"lane_bytes":bytes,"read_bytes":bytes.iter().sum::<u64>(),"reads":reads}))
}

impl Study<'_> {
    pub(super) fn opened(
        &self,
        v: &Value,
        op: &str,
        held: Option<usize>,
        loss: Option<Loss>,
    ) -> Result<()> {
        let a = &self.trial.arm;
        let missing = held.map_or(0, |h| 1 << h);
        Arm::envelope(v, &format!("cell-{op}"))?;
        a.bound(v, missing)?;
        verify::cold(a, v, missing | loss.map_or(0, |c| 1 << c.target))?;
        ensure(
            v["generation"] == self.trial.generation
                && v["lanes"] == self.lanes
                && v["open_directory"] == self.trial.geometry.cold
                && v["open_cells"] == cold_parts(a, self.lanes, held, loss)?,
            "wrong cell open, target or physical read charges",
        )
    }

    pub(super) fn check_probe(&self, v: &Value) -> Result<()> {
        let a = &self.trial.arm;
        self.opened(v, "probe", None, None)?;
        answers::verify(a.run.subject, &a.plan, &v["probe"], false)?;
        verify::slots(a, &v["probe"]["point_io"], 0)?;
        self.trial.point_charges(v)?;
        ensure(
            v["probe"]["point_cells"] == oracle::fanout(a, self.lanes, None)?
                && v["probe"]["feed_audit_io"]
                    == self.trial.baseline["healthy"]["probe"]["feed_audit_io"],
            "wrong cell point fanout or feed",
        )
    }

    pub(super) fn check_run(
        &self,
        v: &Value,
        c: Loss,
        elapsed: u64,
        paced: bool,
        concurrent: bool,
    ) -> Result<()> {
        let a = &self.trial.arm;
        let g = &self.trial.geometry;
        let bill = oracle::expected(a, self.lanes, c.target, c.held, c.mask, g.ends.len())?;
        let charged = [
            "target_read_bytes",
            "donor_bytes",
            "record_bytes",
            "written_bytes",
            "readback_bytes",
        ]
        .iter()
        .try_fold(
            g.total_routes() + g.total_witnesses(),
            |sum, k| -> Result<u64> { Ok(sum + number(&bill, k)?) },
        )?;
        let (idle, busy) = if paced { (IDLE, BUSY) } else { (0, 0) };
        let duration = number(v, "elapsed_us")?;
        let wait = number(v, "paced_us")?;
        let turns = number(v, "busy_turns")?;
        ensure(
            v["work"] == bill
                && v["charged_bytes"] == charged
                && v["policy"] == json!({"extents":4096,"idle_bps":idle,"busy_bps":busy})
                && (1..=elapsed).contains(&duration)
                && wait <= duration
                && turns <= g.ends.len() as u64
                && (concurrent || turns == 0)
                && (if paced {
                    u128::from(duration) * u128::from(idle) >= u128::from(charged) * 1_000_000
                } else {
                    wait == 0
                }),
            &format!(
                "cell sweep work, direction, or pacing differed for {c:?}: {} vs {bill}",
                v["work"]
            ),
        )
    }

    pub(super) fn check_incident(&self, v: &Value, c: Loss) -> Result<()> {
        let g = &self.trial.geometry;
        ensure(v["mask"] == c.mask, "different cell loss")?;
        for (label, mask) in [("first", c.mask), ("restart", 0)] {
            let s = &v[label];
            self.opened(s, "sweep", Some(c.held), (mask != 0).then_some(c))?;
            self.check_run(
                &s["sweep"],
                Loss { mask, ..c },
                number(s, "elapsed_us")?,
                false,
                false,
            )?;
            ensure(
                s["directory"] == g.count(0..g.ends.len(), g.ends.len()),
                "unverified device pass",
            )?;
        }
        let back = &v["back"];
        self.opened(back, "return", None, None)?;
        verify::bill(
            &self.trial.arm,
            &back["return"],
            c.held,
            None,
            0..g.ends.len(),
            Target::Intact,
        )?;
        ensure(
            back["directory"] == g.count(0..g.ends.len(), 0)
                && number(&back["return"], "elapsed_us")? <= number(back, "elapsed_us")?,
            "incomplete group handback",
        )
    }

    fn check_watch(&self, v: &Value) -> Result<()> {
        self.opened(
            v,
            "watch",
            Some(0),
            Some(Loss {
                target: 3,
                held: 0,
                mask: 1,
            }),
        )?;
        let passes = v["passes"]
            .as_array()
            .filter(|v| v.len() == 2)
            .ok_or_else(|| invalid("missing automatic sweeps"))?;
        let mut elapsed = 0u64;
        for (i, p) in passes.iter().enumerate() {
            ensure(
                p["pass"] == i + 1 && p["unavailable"] == 1,
                "incorrect automatic coverage",
            )?;
            let groups = p["groups"]
                .as_array()
                .filter(|v| v.len() == 3)
                .ok_or_else(|| invalid("credited absent group"))?;
            for (t, w) in (1..4).zip(groups) {
                let c = Loss {
                    target: t,
                    held: 0,
                    mask: u8::from(t == 3 && i == 0),
                };
                self.check_run(w, c, number(v, "elapsed_us")?, false, false)?;
                elapsed = elapsed
                    .checked_add(number(w, "elapsed_us")?)
                    .ok_or_else(|| invalid("automatic time overflow"))?;
            }
        }
        let g = &self.trial.geometry;
        ensure(
            elapsed <= number(v, "elapsed_us")?
                && v["directory"]
                    == json!({"root_bytes":geometry::ROOT,
            "route_reads":6*g.ends.len(),"route_bytes":6*g.total_routes(),"witness_reads":6*g.ends.len(),
            "witness_bytes":6*g.total_witnesses()}),
            "wrong automatic directory charges",
        )
    }

    fn check_mixed(&self, v: &Value, paced: bool) -> Result<()> {
        let g = &self.trial.geometry;
        let c = Loss {
            target: 3,
            held: 0,
            mask: 1,
        };
        self.opened(v, "mixed", Some(0), Some(c))?;
        verify::mixed_intervals(&self.trial.arm, v, 3, 0, true)?;
        self.check_run(
            &v["mixed"]["repair"],
            c,
            number(&v["mixed"], "elapsed_us")?,
            paced,
            true,
        )?;
        self.trial.point_charges(v)?;
        let old = self.trial.baseline["mixed"]
            .as_array()
            .and_then(|s| s.iter().find(|v| v["target"] == 3 && v["held"] == 0))
            .ok_or_else(|| invalid("missing matched mixed control"))?;
        ensure(
            v["mixed_directory"] == g.count(0..g.ends.len(), g.ends.len())
                && v["probe"]["point_cells"]
                    == oracle::fanout(&self.trial.arm, self.lanes, Some(0))?
                && v["probe"]["feed_audit_io"] == old["active"]["probe"]["feed_audit_io"],
            "mixed cell accounting differed",
        )
    }

    pub(super) fn check(&self, v: &Value, prior: &Value) -> Result<()> {
        ensure(
            v["lanes"] == self.lanes
                && v["modeled_losses"] == self.expected.len()
                && v["invalid_policy_refused"] == true
                && v["invalid_page_refused"] == true
                && v["paced_first"] == self.trial.arm.run.reverse,
            "incomplete device policy, schedule or admission",
        )?;
        self.check_build(&v["build"])?;
        self.check_probe(&v["probe"])?;
        self.check_probe(&v["final"])?;
        let rows = v["incidents"]
            .as_array()
            .filter(|r| r.len() == self.selected.len())
            .ok_or_else(|| invalid("incomplete device loss matrix"))?;
        for (&loss, actual) in self.selected.iter().zip(rows) {
            self.check_incident(actual, loss)?;
        }
        self.check_watch(&v["watch"])?;
        self.check_mixed(&v["mixed"]["free"], false)?;
        self.check_mixed(&v["mixed"]["paced"], true)?;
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
            "device allocation or price does not replay",
        )
    }
}
