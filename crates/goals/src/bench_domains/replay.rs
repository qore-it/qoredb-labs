//! Read-only replay. Only caller-selected files are opened; no recorded command runs.
use super::*;
use qoredb_goals::canonical::sha256_hex;
use std::io::Read;
use verify::Target;

fn rows<'a>(v: &'a Value, key: &str, n: usize) -> Result<&'a [Value]> {
    v[key]
        .as_array()
        .filter(|a| a.len() == n)
        .map(Vec::as_slice)
        .ok_or_else(|| invalid(&format!("wrong {key} inventory")))
}

impl Arm<'_> {
    fn operation(&self, v: &Value, op: &str, missing: u8) -> Result<()> {
        Self::envelope(v, op)?;
        self.bound(v, missing)?;
        if matches!(op, "repair" | "return") {
            ensure(
                number(&v[op], "elapsed_us")? <= number(v, "elapsed_us")?,
                "impossible repair duration",
            )?;
        }
        Ok(())
    }

    fn replay_points(&self, v: &Value, mask: u8) -> Result<()> {
        self.operation(v, "probe", mask)?;
        verify::cold(self, v, mask)?;
        answers::verify(self.run.subject, &self.plan, &v["probe"], false)?;
        verify::slots(self, &v["probe"]["point_io"], mask)
    }

    fn replay_damage(&self, d: &Value) -> Result<()> {
        let slot = self.plan.roles[0][0];
        let target = slot / 2;
        let held = (target + 1) % self.groups;
        let file = self
            .plan
            .files
            .iter()
            .find(|(p, _)| p.starts_with(format!("slot-{slot}")) && self.plan.file_units[*p] == 0)
            .ok_or_else(|| invalid("no damaged file"))?;
        ensure(
            d["changed_slot"] == slot
                && d["file_bytes"] == file.1.len()
                && [
                    "tampered_seal_refused",
                    "three_lost_refused",
                    "split_refused",
                    "exhausted_refused",
                ]
                .iter()
                .all(|key| d[*key] == true),
            "missing fault control",
        )?;
        self.operation(&d["fallback"], "probe", 1 << held)?;
        let v = &d["fallback"]["probe"];
        ensure(
            v["point_sha256"] == self.run.subject.expected.points
                && v["feed_sha256"] == self.run.subject.expected.original
                && number(&v["point_io"], "reads")? > self.plan.point_reads
                && number(&v["point_io"], "rejected")? > 0,
            "missing basis rejection",
        )?;
        self.operation(&d["heal"], "repair", 1 << held)?;
        verify::bill(
            self,
            &d["heal"]["repair"],
            target,
            Some(held),
            0..self.plan.counts.len(),
            Target::Damaged(file.1.len() as u64),
        )
    }

    fn replay_restart(&self, r: &Value) -> Result<u64> {
        let count = self.plan.counts.len();
        let target = self.groups - 1;
        ensure(
            r["complete_first_page"] == (count == 1),
            "wrong restart window",
        )?;
        for (label, units, state) in [
            ("first", 0..1, Target::Empty),
            ("resumed", 1..count, Target::Empty),
            ("from_zero", 0..count, Target::Partial(1)),
        ] {
            if units.is_empty() {
                ensure(
                    r.get(label) == Some(&Value::Null),
                    "unexpected continuation",
                )?;
                continue;
            }
            self.operation(&r[label], "repair", 1)?;
            verify::bill(self, &r[label]["repair"], target, Some(0), units, state)?;
        }
        let first = &r["first"]["repair"];
        let extra = number(first, "donor_bytes")?
            + number(first, "record_bytes")?
            + number(first, "written_bytes")?;
        ensure(r["extra_bytes"] == extra, "unbilled restart work")?;
        Ok(extra)
    }

    fn replay_incidents(&self, r: &Value) -> Result<(u64, u64)> {
        let n = self.groups;
        let count = n * (n - 1);
        let mut degraded = rows(r, "degraded", count / 2)?.iter();
        let repairs = rows(r, "repairs", count)?;
        let mixed = rows(r, "mixed", count)?;
        let units = 0..self.plan.counts.len();
        let (mut peak_open, mut peak_work) = (number(&r["healthy"], "open_us")?, 0);
        let mut order: Vec<_> = (0..n)
            .flat_map(|a| (0..n).filter(move |b| a != *b).map(move |b| (a, b)))
            .collect();
        if self.run.reverse {
            order.reverse();
        }
        for (i, (t, h)) in order.into_iter().enumerate() {
            let mask = (1 << h) | (1 << t);
            if t < h {
                self.replay_points(
                    degraded
                        .next()
                        .ok_or_else(|| invalid("missing paired loss"))?,
                    mask,
                )?;
            }
            let incident = &repairs[i];
            let pair = &mixed[i];
            ensure(
                [incident, pair]
                    .iter()
                    .all(|x| x["target"] == t && x["held"] == h)
                    && pair["active_first"] == (self.run.reverse ^ (i % 2 != 0)),
                "wrong incident or arm order",
            )?;
            let page = &incident["page"];
            self.operation(page, "repair", 1 << h)?;
            verify::cold(self, page, mask)?;
            verify::bill(
                self,
                &page["repair"],
                t,
                Some(h),
                units.clone(),
                Target::Empty,
            )?;
            let us = number(&page["repair"], "elapsed_us")?;
            ensure(us > 0, "missing repair time")?;
            peak_work = peak_work.max(us);
            peak_open = peak_open.max(number(page, "open_us")?);
            let back = &incident["handback"];
            self.operation(back, "return", 0)?;
            verify::cold(self, back, 0)?;
            verify::bill(
                self,
                &back["return"],
                h,
                None,
                units.clone(),
                Target::Intact,
            )?;
            for (field, active) in [("active", true), ("control", false)] {
                self.operation(&pair[field], "mixed", 1 << h)?;
                verify::cold(self, &pair[field], mask)?;
                verify::mixed(self, &pair[field], t, h, active)?;
            }
        }
        Ok((peak_open, peak_work))
    }

    fn replay(&self, r: &Value) -> Result<Value> {
        let b = &r["build"]["build"];
        Self::envelope(&r["build"], "build")?;
        verify::build(self, b)?;
        let allocated = self.complete()?;
        ensure(
            r["allocated_bytes"] == allocated,
            "physical allocation changed",
        )?;
        self.replay_points(&r["healthy"], 0)?;
        self.replay_points(&r["final"], 0)?;
        self.replay_damage(&r["damaged"])?;
        let extra = self.replay_restart(&r["restart"])?;
        let (open, repair) = self.replay_incidents(r)?;
        let price = pricing::assess(
            &self.run.subject.report,
            &pricing::Input {
                groups: self.groups,
                group_bytes: self.plan.group_bytes,
                peak_bytes: self
                    .plan
                    .links
                    .iter()
                    .flatten()
                    .copied()
                    .max()
                    .ok_or_else(|| invalid("empty matrix"))?,
                point_bytes: self.plan.point_bytes,
                point_reads: self.plan.point_reads,
                cold_record_bytes: number(&self.layout, "record_bytes")?,
                seal_bytes: number(b, "seal_bytes")?,
                cold_read_bytes: number(&r["healthy"]["cold"], "read_bytes")?,
                repair_record_bytes: number(&self.layout, "record_bytes")?,
                repair_us: repair,
                restart_us: open,
                partial_repair_bytes: extra,
                allocated_bytes: allocated,
                map_bytes: self.map_bytes,
            },
        )?;
        ensure(r["pricing"] == price, "recorded prices differ from replay")?;
        let reopen = extra_open(&price, number(&self.layout, "ranges")?)?;
        Ok(json!({"groups":self.groups,"allocated_bytes":allocated,
            "verified_files":self.plan.files.len(),"optimistic_restart":reopen}))
    }
}

// With a perfect durable cursor only the extra open remains; no work is reissued.
fn extra_open(price: &Value, ranges: u64) -> Result<Value> {
    let r = &price["repair"];
    let b = &price["budget"];
    let h = u128::from(number(b, "history_bytes")?);
    let logical = u128::from(number(&price["geometry"], "logical_bytes")?);
    let seconds = u128::from(number(b, "repair_seconds")?);
    let volume = u128::from(number(r, "sample_bytes")?) + u128::from(number(r, "cold_open_bytes")?);
    let phase = volume
        .checked_mul(h)
        .ok_or_else(|| invalid("reopen rate overflow"))?
        .div_ceil(logical * seconds);
    let total = phase.max(u128::from(number(r, "return_phase_bps")?))
        + u128::from(number(r, "foreground_bps")?)
        + u128::from(number(r, "audit_replay_phase_bps")?);
    let total = u64::try_from(total).map_err(|_| invalid("restart price out of bounds"))?;
    Ok(json!({"ranges":ranges,"shared_bps":total,
        "fits_with_headroom":price["screens"]["link_shortfall_bps"]==0
            && total<=number(&price["screens"],"usable_shared_bps")?,
        "planning_only":true,"extra_work":"second open only, no repeated repair"}))
}

pub(super) fn check(
    subject: &Subject,
    bin: &Binary,
    work: &Path,
    deadline: Instant,
) -> Result<Value> {
    let file = work.join("report.json");
    let meta = file.symlink_metadata()?;
    const MAX: u64 = 16 * 1024 * 1024;
    ensure(
        work.symlink_metadata()?.is_dir() && meta.is_file() && meta.len() <= MAX,
        "expected bounded domain result",
    )?;
    let mut bytes = Vec::new();
    fs::File::open(file)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 == meta.len(),
        "domain result changed during read",
    )?;
    let v: Value = serde_json::from_slice(&bytes)?;
    let artifact = bin.artifact();
    ensure(
        v["schema"] == "qoredb-goals/bench-domains/v1"
            && v["status"] == "passed"
            && v["qualification"] == "none"
            && v.get("failure") == Some(&Value::Null)
            && v["binary"]["sha256"] == artifact.sha256
            && v["binary"]["bytes"] == artifact.bytes
            && v["catalog_sha256"] == subject.catalog_hash
            && v["trial_sha256"] == subject.digest
            && v["request_sha256"] == subject.report["fingerprint"]
            && v["budget"] == subject.report["budget"]
            && v["manifest_sha256"] == subject.inventory.manifest_sha256
            && v["store_id"] == json!(subject.id)
            && v["logical_bytes"] == subject.report["comparison"]["logical_bytes"]
            && v["ranges"] == subject.inventory.ranges,
        "wrong domain result, subject or binary",
    )?;
    let reverse = match v["order"].as_str() {
        Some("forward") => false,
        Some("reverse") => true,
        _ => return Err(invalid("missing order")),
    };
    let run = Run {
        subject,
        bin,
        deadline,
        reverse,
        work: work.canonicalize()?,
    };
    let runs = rows(&v, "runs", 3)?;
    let mut verified = Vec::new();
    for (groups, r) in (4..=6).zip(runs) {
        ensure(r["groups"] == groups, "wrong domain arm")?;
        let plan = oracle::build(
            &subject.inventory,
            &subject.individual,
            &subject.counts,
            groups,
        )?;
        let root = run.work.join(format!("groups-{groups}"));
        ensure(
            root.symlink_metadata()?.is_dir(),
            "missing or redirected layout",
        )?;
        let arm = Arm {
            run: &run,
            plan,
            groups,
            db: root.join("catalog"),
            tier: root.join("media"),
            root,
            layout: r["build"]["build"]["layout"].clone(),
            map_bytes: number(&r["build"]["build"], "map_bytes")?,
        };
        verified.push(arm.replay(r)?);
    }
    ensure(
        v["comparison"] == run.summary(runs),
        "comparison differs from measured arms",
    )?;
    bin.verify()?;
    subject.check()?;
    Ok(
        json!({"schema":"qoredb-goals/verify-domains/v1","verified":true,"report_sha256":sha256_hex(&bytes),
        "trial_sha256":subject.digest,"qualification":"none","comparison":v["comparison"],"media":verified}),
    )
}
