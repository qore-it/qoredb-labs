use super::*;

impl Trial<'_> {
    pub(super) fn binding(&self, v: &Value, op: &str, missing: u8) -> Result<()> {
        Arm::envelope(v, &format!("indexed-{op}"))?;
        self.arm.bound(v, missing)?;
        ensure(
            v["generation"] == self.generation && v["open_directory"] == self.geometry.cold,
            "stale generation or unbounded open",
        )
    }

    pub(super) fn check_enrollment(&self, issued: &Value) -> Result<()> {
        self.check_issue(issued, "enroll")
    }

    pub(super) fn check_issue(&self, issued: &Value, op: &str) -> Result<()> {
        let a = &self.arm;
        let e = &issued["enrollment"];
        Arm::envelope(issued, op)?;
        verify::cold(a, issued, 0)?;
        let nonce: [u8; 16] = serde_json::from_value(e["nonce"].clone())?;
        let expected = commitment::generation(a, nonce)?;
        let g = &self.geometry;
        let size = a
            .run
            .subject
            .trial
            .join("grouped/store.qdb")
            .metadata()?
            .len();
        ensure(
            issued["initial_bytes"] == size
                && number(issued, "final_bytes")? > 0
                && number(issued, "initial_allocated_bytes")? > 0
                && number(issued, "final_allocated_bytes")? > 0
                && expected == self.generation
                && e["generation"] == expected
                && e["layout"] == a.layout
                && e["root_bytes"] == geometry::ROOT
                && e["route_bytes"] == g.total_routes()
                && e["witness_bytes"] == g.total_witnesses()
                && e["checked_bytes"] == a.layout["coded_bytes"]
                && e["proof_bytes"] == a.layout["record_bytes"]
                && e["table_keys_bytes"] == 8 * (1 + 2 * g.ends.len())
                && number(e, "elapsed_us")? <= number(issued, "elapsed_us")?,
            "enrollment root, records, coverage or seal differ from the verified source",
        )
    }

    pub(super) fn check_probe(&self, v: &Value, missing: u8, unavailable: u8) -> Result<()> {
        self.binding(v, "probe", missing)?;
        verify::cold(&self.arm, v, unavailable)?;
        answers::verify(self.arm.run.subject, &self.arm.plan, &v["probe"], false)?;
        verify::slots(&self.arm, &v["probe"]["point_io"], unavailable)?;
        let matched = if unavailable == 0 {
            &self.baseline["healthy"]
        } else {
            self.baseline["degraded"]
                .as_array()
                .and_then(|rows| rows.iter().find(|r| r["missing"] == unavailable))
                .ok_or_else(|| invalid("missing matched degraded pass"))?
        };
        ensure(
            v["probe"]["feed_audit_io"] == matched["probe"]["feed_audit_io"],
            "feed or audit changed its media requests",
        )?;
        self.point_charges(v)
    }

    pub(super) fn point_charges(&self, v: &Value) -> Result<()> {
        let p = &v["probe"];
        let d = &v["directory"];
        let g = &self.geometry;
        let calls = if self.arm.groups == 4 {
            0
        } else {
            number(&p["feed_audit_io"], "checks")?
        };
        let reads = g.linked + number(&g.point, "reads")?;
        let bytes = g.starting + number(&g.point, "bytes")?;
        let charge = |min: u64| u128::from(bytes) + u128::from(min) * u128::from(calls);
        let amount = u128::from(number(d, "route_bytes")?);
        ensure(
            p["point_directory"] == g.point
                && d["root_bytes"] == geometry::ROOT
                && d["witness_bytes"] == 0
                && d["witness_reads"] == 0
                && reads.checked_add(calls) == d["route_reads"].as_u64()
                && (charge(*g.routes.iter().min().expect("one unit"))
                    ..=charge(*g.routes.iter().max().expect("one unit")))
                    .contains(&amount),
            "sparse routing charged another scope",
        )
    }

    pub(super) fn check_full(&self, v: &Value, t: usize, h: usize) -> Result<()> {
        self.binding(v, "repair", 1 << h)?;
        verify::cold(&self.arm, v, (1 << h) | (1 << t))?;
        let units = 0..self.geometry.ends.len();
        verify::bill(
            &self.arm,
            &v["repair"],
            t,
            Some(h),
            units.clone(),
            Target::Empty,
        )?;
        ensure(
            v["directory"] == self.geometry.count(units, 0)
                && number(&v["repair"], "elapsed_us")? <= number(v, "elapsed_us")?,
            "full repair has inconsistent work",
        )
    }

    pub(super) fn first(&self, v: &Value, t: usize, h: usize) -> Result<()> {
        self.binding(v, "repair", 1 << h)?;
        verify::cold(&self.arm, v, (1 << h) | (1 << t))?;
        verify::bill(&self.arm, &v["repair"], t, Some(h), 0..1, Target::Empty)?;
        ensure(
            v["directory"] == self.geometry.count(0..1, 0)
                && number(&v["repair"], "elapsed_us")? <= number(v, "elapsed_us")?,
            "first extent has inconsistent work",
        )
    }

    pub(super) fn partial_open(&self, v: &Value, t: usize, h: usize) -> Result<()> {
        let first = 1 << h;
        let last = if self.geometry.ends.len() == 1 {
            first
        } else {
            first | (1 << t)
        };
        verify::boundaries(&self.arm, v, first, last)
    }

    fn receipt(&self, value: &Value, t: usize, h: usize) -> Result<()> {
        self.receipt_at(value, t, h, 1)
    }

    pub(super) fn receipt_at(
        &self,
        value: &Value,
        t: usize,
        h: usize,
        completed: usize,
    ) -> Result<()> {
        let n = self.geometry.ends.len();
        let s = &self.arm.run.subject.inventory;
        ensure(
            value.as_object().is_some_and(|r| r.len() == 8)
                && value["target"] == t
                && value["withheld"] == h
                && value["after"] == self.geometry.ends[completed - 1]
                && value["prefix"] == self.geometry.prefix(t, completed)
                && value["verified_ranges"] == s.ranges
                && value["verified_through"] == s.transactions,
            "continuation did not freshly verify the target",
        )?;
        if n == completed {
            ensure(
                value.get("suffix") == Some(&Value::Null),
                "terminal check claimed a repair",
            )?;
        } else {
            verify::bill(
                &self.arm,
                &value["suffix"],
                t,
                Some(h),
                completed..n,
                Target::Empty,
            )?;
            ensure(
                number(&value["suffix"], "elapsed_us")? <= number(value, "elapsed_us")?,
                "suffix outlasted the entire renewal",
            )?;
        }
        Ok(())
    }

    pub(super) fn check_incident(&self, v: &Value, t: usize, h: usize) -> Result<()> {
        let g = &self.geometry;
        let units = 0..g.ends.len();
        self.check_full(&v["full"], t, h)?;
        self.first(&v["first"], t, h)?;
        let resume = &v["resume"];
        self.binding(resume, "resume", 1 << h)?;
        self.partial_open(resume, t, h)?;
        self.receipt(&resume["resume"], t, h)?;
        ensure(
            resume["directory"] == g.count(units.clone(), 1)
                && number(&resume["resume"], "elapsed_us")? <= number(resume, "elapsed_us")?,
            "wrong continuation charges",
        )?;
        self.check_return(&v["back"], h)
    }

    pub(super) fn check_return(&self, back: &Value, h: usize) -> Result<()> {
        let g = &self.geometry;
        let units = 0..g.ends.len();
        self.binding(back, "return", 0)?;
        verify::cold(&self.arm, back, 0)?;
        verify::bill(
            &self.arm,
            &back["return"],
            h,
            None,
            units.clone(),
            Target::Intact,
        )?;
        ensure(
            back["directory"] == g.count(units, 0)
                && number(&back["return"], "elapsed_us")? <= number(back, "elapsed_us")?,
            "wrong return charges",
        )
    }

    fn check_mixed(&self, pair: &Value, resumed: bool) -> Result<()> {
        let a = &self.arm;
        let g = &self.geometry;
        let target = a.groups - 1;
        self.first(&pair["first"], target, 0)?;
        let v = &pair["run"];
        self.binding(v, "mixed", 1)?;
        self.partial_open(v, target, 0)?;
        verify::mixed_intervals(a, v, target, 0, true)?;
        let matched = self.baseline["mixed"]
            .as_array()
            .and_then(|rows| {
                rows.iter()
                    .find(|r| r["target"] == target && r["held"] == 0)
            })
            .ok_or_else(|| invalid("missing matched growing history"))?;
        ensure(
            v["probe"]["feed_audit_io"] == matched["active"]["probe"]["feed_audit_io"],
            "grown feed or audit changed its media requests",
        )?;
        self.point_charges(v)?;
        let bill = &v["mixed"]["repair"];
        if resumed {
            self.receipt(bill, target, 0)?;
        } else {
            verify::bill(
                a,
                bill,
                target,
                Some(0),
                0..g.ends.len(),
                Target::Partial(1),
            )?;
        }
        let extra = usize::from(resumed && g.ends.len() > 1);
        let mut reads = g.linked + g.ends.len() as u64 + extra as u64;
        let mut bytes = g.starting + g.total_routes() + if extra == 1 { g.routes[1] } else { 0 };
        if a.groups != 4 {
            let inv = &a.run.subject.inventory;
            for i in 0..16 {
                let pos = i * inv.transactions as usize / 16;
                let count = 1 + u64::from(inv.frames[pos].anchor.is_some());
                let unit = g.ends.partition_point(|v| *v <= pos as u64);
                reads += count;
                bytes += g.routes[unit] * count;
            }
        }
        ensure(
            pair["retired"] == true
                && v["mixed_directory"]
                    == json!({
            "root_bytes":geometry::ROOT,"route_reads":reads,"route_bytes":bytes,
            "witness_reads":u64::from(resumed),"witness_bytes":if resumed {g.witnesses[0]} else {0}}),
            "mixed access charged the wrong routes or witnesses",
        )
    }

    pub(super) fn fault_site(&self) -> Result<(&PathBuf, &Vec<u8>)> {
        let a = &self.arm;
        let groups = a.groups;
        a.plan
            .files
            .iter()
            .find(|(p, _)| {
                a.plan.file_units[*p] == 0
                    && [2 * groups - 2, 2 * groups - 1]
                        .iter()
                        .any(|slot| p.starts_with(format!("slot-{slot}")))
            })
            .ok_or_else(|| invalid("missing renewal target"))
    }

    pub(super) fn check(&self, arm: &Value) -> Result<()> {
        let a = &self.arm;
        let n = a.groups;
        ensure(
            arm["groups"] == n
                && arm["full_map_bytes"] == self.baseline["healthy"]["map_bytes"]
                && (1..=16384).contains(&a.map_bytes)
                && arm["refusals"]
                    == json!({
                "wrong_epoch":true,"duplicate":true,"split":true,"wrong_revoke":true,"revoked":true}),
            "missing refusal or invalid memory bound",
        )?;
        self.check_enrollment(&arm["enroll"])?;
        self.check_probe(&arm["probe"], 0, 0)?;
        let native = if n == 4 {
            json!({"first":native::expected(a,a.plan.counts[0],0)?,
            "repeat":native::expected(a,a.plan.roles.len(),a.plan.counts[0])?})
        } else {
            Value::Null
        };
        ensure(
            arm.get("native") == Some(&native),
            "wrong ordinary targeted control",
        )?;
        let damage = &arm["damaged"];
        let size = self.fault_site()?.1.len() as u64;
        ensure(
            damage["bytes"] == size
                && damage["missing_refused"] == true
                && damage["changed_refused"] == true,
            "missing stale-prefix refusal",
        )?;
        self.binding(&damage["heal"], "repair", 1)?;
        ensure(
            damage["heal"]["directory"] == self.geometry.count(0..a.plan.counts.len(), 0)
                && number(&damage["heal"]["repair"], "elapsed_us")?
                    <= number(&damage["heal"], "elapsed_us")?,
            "fault repair charges changed",
        )?;
        verify::bill(
            a,
            &damage["heal"]["repair"],
            n - 1,
            Some(0),
            0..a.plan.counts.len(),
            Target::Damaged(size),
        )?;
        let ordered = arm["incidents"]
            .as_array()
            .filter(|v| v.len() == n * (n - 1))
            .ok_or_else(|| invalid("missing ordered renewals"))?;
        let paired = arm["degraded"]
            .as_array()
            .filter(|v| v.len() == ordered.len() / 2)
            .ok_or_else(|| invalid("missing degraded probes"))?;
        let (mut i, mut j) = (0, 0);
        for t in 0..n {
            for h in 0..n {
                if t == h {
                    continue;
                }
                if t < h {
                    self.check_probe(&paired[j], 1 << h, (1 << t) | (1 << h))?;
                    j += 1;
                }
                self.check_incident(&ordered[i], t, h)?;
                i += 1;
            }
        }
        ensure(
            arm["mixed"]["continued_first"] == (a.run.reverse ^ (a.groups % 2 == 1)),
            "wrong continuation order",
        )?;
        self.check_mixed(&arm["mixed"]["from_zero"], false)?;
        self.check_mixed(&arm["mixed"]["continued"], true)?;
        ensure(
            arm["pricing"] == self.price(arm)?,
            "renewal prices do not replay",
        )?;
        ensure(
            arm["allocated_bytes"] == a.complete()?,
            "renewal file allocation changed",
        )?;
        Ok(())
    }

    pub(super) fn price(&self, item: &Value) -> Result<Value> {
        let mut worst = 0;
        let mut restart = 0;
        let mut full = 0;
        for p in item["incidents"]
            .as_array()
            .ok_or_else(|| invalid("no renewal observations"))?
        {
            let first = number(&p["first"]["repair"], "elapsed_us")?;
            let next = number(&p["resume"]["resume"], "elapsed_us")?;
            worst = worst.max(
                first
                    .checked_add(next)
                    .ok_or_else(|| invalid("duration overflow"))?,
            );
            restart = restart
                .max(number(&p["resume"], "open_us")?)
                .max(number(&p["first"], "open_us")?);
            full = full.max(number(&p["full"]["repair"], "elapsed_us")?);
        }
        let g = &self.geometry;
        let enroll = &item["enroll"];
        let input = pricing::Input {
            root_bytes: geometry::ROOT,
            route_bytes: g.total_routes(),
            witness_bytes: g.total_witnesses(),
            cold_route_bytes: g.starting,
            point_route_bytes: number(&g.point, "bytes")?,
            first_route_bytes: g.routes[0],
            first_witness_bytes: g.witnesses[0],
            first_target_bytes: g.prefix_h,
            first_record_bytes: self.arm.plan.counts[0] as u64 * 408,
            first_peak_bytes: g.first_peak,
            control_target_bytes: g.control_target,
            control_peak: g.control_peak,
            full_us: full,
            table_keys_bytes: number(&enroll["enrollment"], "table_keys_bytes")?,
            catalog_added_bytes: number(enroll, "final_bytes")?
                .saturating_sub(number(enroll, "initial_bytes")?),
            install_read_bytes: number(&enroll["enrollment"], "checked_bytes")?,
            restart_us: restart,
            repair_us: worst,
        };
        let mut result = pricing::assess(self.baseline, &input)?;
        let allocated = number(enroll, "final_allocated_bytes")?;
        let before = number(enroll, "initial_allocated_bytes")?;
        ensure(
            [allocated, before]
                .into_iter()
                .all(|v| v.is_multiple_of(512)),
            "misaligned catalog allocation",
        )?;
        result["retained"]["allocated_delta_bytes"] = json!(
            i64::try_from(i128::from(allocated) - i128::from(before))
                .map_err(|_| invalid("allocation delta overflow"))?
        );
        result["retained"]["slot_files_bytes"] = json!(number(item, "allocated_bytes")?);
        Ok(result)
    }
}
