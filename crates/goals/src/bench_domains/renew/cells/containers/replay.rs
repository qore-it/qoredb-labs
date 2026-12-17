use super::super::super::pricing::arithmetic::add;
use super::*;
mod damage;

impl Packed<'_> {
    fn io(&self, reads: u64) -> Result<Value> {
        let row = self.shape.row_bytes / self.study.trial.geometry.ends.len() as u64;
        let bytes = reads
            .checked_mul(row)
            .ok_or_else(|| invalid("address charge overflow"))?;
        Ok(json!({"header_bytes":100,"reads":reads,"row_bytes":bytes}))
    }

    fn envelope(&self, v: &Value, op: &str, map: u64, held: Option<usize>) -> Result<()> {
        let a = &self.study.trial.arm;
        Arm::envelope(v, &format!("pack-{op}"))?;
        ensure(
            v["generation"] == self.study.trial.generation
                && v["root"] == self.shape.root
                && v["mode"] == self.mode()
                && v["layout"] == a.layout
                && v["lanes"] == self.study.lanes
                && v["head"] == a.run.subject.inventory.transactions + 6
                && v["map_bytes"] == map
                && (1..=16_384).contains(&map)
                && v["missing"] == held.map_or(0, |i| 1usize << i)
                && v["open_directory"] == self.study.trial.geometry.cold
                && v["open_addresses"] == self.io(2)?
                && number(v, "open_us")? <= number(v, "elapsed_us")?,
            "packed layout, header, missing group or open changed",
        )
    }

    fn opened(
        &self,
        v: &Value,
        op: &str,
        map: u64,
        held: Option<usize>,
        loss: Option<Loss>,
    ) -> Result<()> {
        let s = &self.study;
        self.envelope(v, op, map, held)?;
        verify::cold(
            &s.trial.arm,
            v,
            held.map_or(0, |g| 1 << g) | loss.map_or(0, |c| 1 << c.target),
        )?;
        let io = billing::cold(
            &s.trial.arm,
            &self.shape,
            s.lanes,
            self.contiguous,
            held,
            loss.map(|c| (c.target, c.mask)),
        )?;
        ensure(v["open_cells"] == io, "incorrect packed cold span traffic")
    }

    pub(super) fn check_build(&self, v: &Value) -> Result<()> {
        let s = &self.study;
        let a = &s.trial.arm;
        Arm::envelope(v, "pack-build")?;
        verify::cold(a, v, 0)?;
        let b = &v["build"];
        let g = &s.trial.geometry;
        let cost = a.plan.group_bytes * 4;
        ensure(
            v["generation"] == s.trial.generation
                && v["root"] == self.shape.root
                && v["mode"] == self.mode()
                && v["layout"] == a.layout
                && v["directory"] == g.count(0..g.ends.len(), g.ends.len())
                && v["record_bytes"] == a.layout["record_bytes"]
                && v["addresses"] == self.io(g.ends.len() as u64)?
                && number(b, "elapsed_us")? <= number(v, "elapsed_us")?
                && *b
                    == json!({
                "lanes":s.lanes,"files":s.files.len(),"source_bytes":cost,"written_bytes":cost,"readback_bytes":cost,
                "seal_bytes":s.seal.len(),"slot_bytes":self.shape.slot_bytes,"elapsed_us":b["elapsed_us"]}),
            "container publication is not the complete planned inventory",
        )
    }

    pub(super) fn check_probe(&self, v: &Value, map: u64, mixed: bool) -> Result<()> {
        let s = &self.study;
        let a = &s.trial.arm;
        let p = &v["probe"];
        let reference = if mixed {
            self.opened(
                v,
                "mixed",
                map,
                Some(0),
                Some(Loss {
                    target: 3,
                    held: 0,
                    mask: 1,
                }),
            )?;
            verify::mixed_intervals(a, v, 3, 0, true)?;
            let r = s.trial.baseline["mixed"]
                .as_array()
                .and_then(|rows| rows.iter().find(|j| j["target"] == 3 && j["held"] == 0))
                .ok_or_else(|| invalid("missing live source control"))?;
            &r["active"]["probe"]
        } else {
            self.opened(v, "probe", map, None, None)?;
            answers::verify(a.run.subject, &a.plan, p, false)?;
            verify::slots(a, &p["point_io"], 0)?;
            &s.trial.baseline["healthy"]["probe"]
        };
        s.trial.point_charges(v)?;
        let count = number(&p["point_io"], "checks")?;
        let total = add(
            &[2, count, number(&p["feed_audit_io"], "checks")?],
            "packed visits",
        )?;
        let io = self.io(count)?;
        let fanout = billing::fanout(a, &self.shape, s.lanes, self.contiguous, mixed.then_some(0))?;
        ensure(
            p["point_cells"] == fanout
                && p["point_addresses"] == json!({"reads":count,"row_bytes":io["row_bytes"]})
                && v["addresses"] == self.io(total)?
                && p["feed_audit_io"] == reference["feed_audit_io"],
            "packed point requests or feed traffic differ",
        )
    }

    fn bill(&self, c: Loss) -> Result<Value> {
        billing::expected(
            &self.study.trial.arm,
            &self.shape,
            self.study.lanes,
            self.contiguous,
            c.target,
            c.held,
            c.mask,
        )
    }

    fn counters(&self, v: &Value, mixed: bool) -> Result<()> {
        let a = &self.study.trial.arm;
        let g = &self.study.trial.geometry;
        let n = g.ends.len();
        let (dir, addresses, visits) = if mixed {
            let inv = &a.run.subject.inventory;
            let count = (0..16)
                .map(|i| {
                    1 + u64::from(
                        inv.frames[i * inv.transactions as usize / 16]
                            .anchor
                            .is_some(),
                    )
                })
                .sum();
            (&v["mixed_directory"], &v["mixed_addresses"], count)
        } else {
            (&v["directory"], &v["addresses"], 0)
        };
        ensure(
            *dir == g.count(0..n, n) && *addresses == self.io(n as u64 + 2 + visits)?,
            "incomplete packed verification walks",
        )
    }

    fn work(&self, v: &Value, expected: &Value, live: bool) -> Result<()> {
        self.counters(v, live)?;
        let g = &self.study.trial.geometry;
        let cost = [
            "record_bytes",
            "target_read_bytes",
            "donor_bytes",
            "written_bytes",
            "readback_bytes",
        ]
        .iter()
        .try_fold(
            g.total_routes() + g.total_witnesses() + self.shape.row_bytes,
            |sum, key| add(&[sum, number(expected, key)?], "packed sweep cost"),
        )?;
        let run = if live {
            &v["mixed"]["repair"]
        } else {
            &v["sweep"]
        };
        let (idle, busy) = if live { (IDLE, BUSY) } else { (0, 0) };
        let elapsed = number(run, "elapsed_us")?;
        let turns = number(run, "busy_turns")?;
        let wait = number(run, "paced_us")?;
        ensure(
            run["work"] == *expected
                && run["charged_bytes"] == cost
                && run["policy"] == json!({"extents":4096,"idle_bps":idle,"busy_bps":busy})
                && (1..=number(v, "elapsed_us")?).contains(&elapsed)
                && wait <= elapsed
                && turns <= self.shape.packs.len() as u64
                && if live {
                    u128::from(elapsed) * u128::from(idle) >= u128::from(cost) * 1_000_000
                } else {
                    turns == 0 && wait == 0
                },
            &format!("wrong packed work or pacing: {} vs {expected}", run["work"]),
        )
    }

    pub(super) fn check_incident(&self, v: &Value, c: Loss, map: u64) -> Result<()> {
        ensure(v["mask"] == c.mask, "wrong device mask")?;
        for (label, mask) in [("first", c.mask), ("restart", 0)] {
            let t = &v[label];
            self.opened(t, "sweep", map, Some(c.held), (mask != 0).then_some(c))?;
            self.work(t, &self.bill(Loss { mask, ..c })?, false)?;
        }
        let back = &v["back"];
        self.opened(back, "return", map, None, None)?;
        self.counters(back, false)?;
        let elapsed = number(&back["return"], "elapsed_us")?;
        let h = self
            .shape
            .lengths
            .iter()
            .map(|v| v[0] + v[1])
            .max()
            .expect("packs");
        let a = &self.study.trial.arm;
        let mut expected = verify::expected_bill(
            a,
            elapsed,
            c.held,
            None,
            0..a.plan.counts.len(),
            Target::Intact,
        )?;
        expected["max_unit_bytes"] = json!(h);
        expected["checked_files"] = json!(
            self.shape
                .lengths
                .iter()
                .flat_map(|v| &v[2 * c.held..2 * c.held + 2])
                .filter(|&&len| len > 0)
                .count()
        );
        ensure(
            elapsed <= number(back, "elapsed_us")? && back["return"] == expected,
            "packed handback or time changed",
        )
    }

    pub(super) fn verify(&self, v: &Value, prior: &Value) -> Result<()> {
        let s = &self.study;
        let map = number(&v["probe"], "map_bytes")?;
        ensure(
            v["lanes"] == s.lanes
                && v["mode"] == self.mode()
                && v["containers"] == self.shape.packs.len()
                && v["mode_refused"] == true
                && v["split_refused"] == (self.shape.packs[0].len() > 1)
                && v["modeled_losses"] == s.expected.len(),
            "missing container controls",
        )?;
        self.check_build(&v["build"])?;
        self.check_probe(&v["probe"], map, false)?;
        self.check_damage(&v["damage"], map)?;
        let incidents = v["incidents"]
            .as_array()
            .filter(|rows| rows.len() == s.selected.len())
            .ok_or_else(|| invalid("incomplete pack incidents"))?;
        for (&loss, item) in s.selected.iter().zip(incidents) {
            self.check_incident(item, loss, map)?;
        }
        self.check_probe(&v["mixed"], map, true)?;
        self.work(
            &v["mixed"],
            &self.bill(Loss {
                target: 3,
                held: 0,
                mask: 1,
            })?,
            true,
        )?;
        self.check_probe(&v["final"], map, false)?;
        let allocation = s.verify_files()?;
        ensure(
            v["allocated_bytes"] == allocation && v["pricing"] == self.price(prior, allocation)?,
            "packed allocation or projected price differs",
        )
    }
}
