use super::super::pricing::arithmetic::{add, sets};
use super::*;

fn fields(c: Case, result: &Value) -> (&Value, Option<&Value>) {
    if c.mixed() {
        (&result["mixed"]["repair"], result["mixed"].get("wire"))
    } else if c.mode == "direct" {
        (&result["resume"], None)
    } else {
        (&result["flow"]["resume"], result["flow"].get("wire"))
    }
}

impl Trial<'_> {
    pub(super) fn verify_incident(
        &self,
        c: Case,
        value: &Value,
        seen: &mut BTreeSet<[u8; 16]>,
    ) -> Result<()> {
        let g = &self.geometry;
        let (t, h) = (c.target, c.held);
        ensure(
            value["mode"] == c.mode && value["terminal"] == c.late,
            "wrong flow interruption or order",
        )?;
        if c.late {
            self.check_full(&value["first"], t, h)?;
        } else {
            self.first(&value["first"], t, h)?;
        }
        let v = &value["restart"];
        self.binding(v, c.action(), 1 << h)?;
        if c.late {
            verify::cold(&self.arm, v, 1 << h)?;
        } else {
            self.partial_open(v, t, h)?;
        }
        let (receipt, wire) = fields(c, v);
        self.receipt_at(receipt, t, h, c.completed)?;
        let elapsed = number(receipt, "elapsed_us")?;
        ensure(
            (1..=number(v, "elapsed_us")?).contains(&elapsed),
            "impossible continuation time",
        )?;
        if c.mode == "direct" {
            ensure(
                wire.is_none() && v.get("flow").is_none(),
                "direct control used a reader",
            )?;
        } else {
            transcript::verify(
                self,
                c,
                wire.ok_or_else(|| invalid("missing target reader"))?,
                elapsed,
                seen,
            )?;
        }
        let mut charge = g.count(0..g.ends.len(), c.completed);
        if c.mixed() {
            verify::mixed_intervals(&self.arm, v, t, h, true)?;
            self.point_charges(v)?;
            let reference = self.baseline["mixed"]
                .as_array()
                .and_then(|rows| rows.iter().find(|r| r["target"] == t && r["held"] == h))
                .ok_or_else(|| invalid("no matched live control"))?;
            ensure(
                v["probe"]["feed_audit_io"] == reference["active"]["probe"]["feed_audit_io"],
                "altered grown media pass",
            )?;
            if !c.late {
                charge["route_reads"] = json!(g.ends.len() + 1);
                charge["route_bytes"] = json!(g.total_routes() + g.routes[c.completed]);
            }
            ensure(v["mixed_directory"] == charge, "wrong mixed directory work")?;
        } else {
            ensure(v["directory"] == charge, "wrong reader directory work")?;
        }
        self.check_return(&value["back"], h)
    }

    fn charges(&self, prior: &Value, late: bool, max_us: u64) -> Result<Value> {
        let n = if late { self.geometry.ends.len() } else { 1 };
        let mut points = 0;
        let mut files = 0;
        for t in 0..4 {
            files = files.max(number(&self.geometry.prefix(t, n), "files")?);
            for h in 0..4 {
                if h == t {
                    continue;
                }
                let slots = verify::point_slots(&self.arm, 1 << h);
                points = points.max(slots[2 * t] + slots[2 * t + 1]);
            }
        }
        let ranges = self.geometry.ends[n - 1] as usize / 6;
        let peak = native::repeated_peak(&self.arm, ranges);
        let mut price = budget::price(prior, files, late, points, peak)?;
        let p = &prior["pricing"];
        let settings = &p["budget"];
        let workers = sets(
            number(settings, "history_bytes")?,
            number(&p["evidence"]["arm"], "logical_bytes")?,
            number(settings, "repair_seconds")?,
            max_us,
        )?;
        price["slowest_digest_session_us"] = json!(max_us);
        price["reader_sets_at_80"] = json!(workers);
        price["worst_point_target_bytes"] = json!(points);
        price["ordinary_peak_bytes"] = json!(peak);
        Ok(price)
    }

    pub(super) fn verify_flow(
        &self,
        sample: &Value,
        prior: &Value,
        schedule: &[Case],
    ) -> Result<Value> {
        let a = &self.arm;
        ensure(
            (1..=16384).contains(&a.map_bytes) && sample["revoked"] == true,
            "bad flow map or generation",
        )?;
        self.check_enrollment(&sample["enroll"])?;
        self.check_probe(&sample["probe"], 0, 0)?;
        self.check_probe(&sample["final"], 0, 0)?;
        let ranges = a.plan.roles.len();
        ensure(
            sample["native_terminal"]
                == json!({"first":native::expected(a,ranges,0)?,
            "repeat":native::expected(a,ranges,ranges)?}),
            "ordinary terminal control differs",
        )?;
        let faults = &sample["faults"];
        ensure(
            ["missing", "changed", "split"]
                .iter()
                .all(|&k| faults[k] == 2),
            "missing worker refusal",
        )?;
        self.check_full(&faults["restored"], 3, 0)?;
        let healed = &faults["healed"];
        self.binding(healed, "repair", 1)?;
        let units = 0..self.geometry.ends.len();
        ensure(
            healed["directory"] == self.geometry.count(units.clone(), 0)
                && number(&healed["repair"], "elapsed_us")? <= number(healed, "elapsed_us")?,
            "invalid reader repair",
        )?;
        verify::bill(
            a,
            &healed["repair"],
            3,
            Some(0),
            units,
            Target::Damaged(self.fault_site()?.1.len() as u64),
        )?;
        let allocated = a.complete()?;
        ensure(
            sample["allocated_bytes"] == allocated,
            "target file allocation changed",
        )?;
        let observed = sample["cases"]
            .as_array()
            .filter(|rows| rows.len() == schedule.len())
            .ok_or_else(|| invalid("incomplete flow experiment"))?;
        let mut seen = BTreeSet::new();
        let mut peaks = [0; 2];
        let mut traffic = [[0; 2]; 2];
        let mut overlaps = Vec::new();
        for (&case, row) in schedule.iter().zip(observed) {
            self.verify_incident(case, row, &mut seen)?;
            let resumed = &row["restart"];
            let (_, wire) = fields(case, resumed);
            if let Some(w) = wire {
                let i = usize::from(case.late);
                let b = add(
                    &[number(w, "request_bytes")?, number(w, "reply_bytes")?],
                    "session bytes",
                )?;
                let slot = &mut traffic[i][usize::from(case.mode == "digest")];
                *slot = (*slot).max(b);
                if case.mode == "digest" {
                    peaks[i] = peaks[i].max(number(w, "elapsed_us")?);
                }
            }
            if case.mixed() {
                let live = &resumed["mixed"];
                overlaps.push(json!({"terminal":case.late,"mode":case.mode,
                    "commits":live["overlap_commits"],"reads":live["overlap_reads"],
                    "elapsed_us":live["elapsed_us"],"restart_us":resumed["restart_us"]}));
            }
        }
        let price = |i: usize| -> Result<Value> {
            let p = self.charges(prior, i == 1, peaks[i])?;
            ensure(
                p["raw_wire_bytes"] == traffic[i][0] && p["digest_wire_bytes"] == traffic[i][1],
                "measured and priced channel peaks disagree",
            )?;
            Ok(p)
        };
        let early = if self.geometry.ends.len() > 1 {
            price(0)?
        } else {
            Value::Null
        };
        Ok(
            json!({"early":early,"terminal":price(1)?,"ordered_losses":12,
            "continuations":schedule.len(),"reader_sessions":seen.len(),"overlaps":overlaps,
            "independence_proven":false,"qualification":"none","planning_only":true}),
        )
    }
}
