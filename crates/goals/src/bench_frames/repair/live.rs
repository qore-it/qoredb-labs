//! Keep the endpoints available. Only the repair arm starts without interior objects.
use super::*;
use crate::bench_server::{process::MirrorBinding, protocol::MirrorOptions};
use qoredb_goals::GoalError;

#[derive(Serialize)]
pub(super) struct Foreground {
    repetition: usize,
    mode: &'static str,
    open_us: u64,
    elapsed_us: u64,
    commits_per_s: f64,
    commit: LatencyRow,
    point: LatencyRow,
    point_bytes: u64,
    checked_before: u64,
    checked_after: u64,
    repaired_during: u64,
    missing_bytes_after: u64,
    drain_us: u64,
    mirror: Value,
    replay_bytes: u64,
    catalog_bytes: u64,
    allocated_primary_bytes: u64,
}

fn number_in(v: &Value, key: &str) -> Result<u64> {
    v[key]
        .as_u64()
        .ok_or_else(|| GoalError::Invalid(format!("invalid tier_mirror {key}")))
}

fn mirror_bytes(lengths: &[u64], checks: u64) -> Option<u64> {
    let one: u64 = lengths.iter().sum();
    let n = lengths.len() as u64;
    let tail = (checks % n) as usize;
    one.checked_mul(checks / n)?
        .checked_add(lengths[..tail].iter().sum())
}

impl Trial<'_> {
    fn verify_status(&self, s: &Value, mode: &str, head: u64, interval: u64) -> Result<u64> {
        let inv = self.inv;
        let enabled = mode != "off";
        let checked = number_in(s, "checked_ranges")?;
        let ranges = checked.min(inv.ranges) as usize;
        let lengths: Vec<_> = inv
            .objects
            .iter()
            .map(|(_, end)| inv.sizes[*end as usize - 1].1)
            .collect();
        let prefix = lengths[..ranges].iter().sum::<u64>();
        let through = if ranges == 0 {
            0
        } else {
            inv.objects[ranges - 1].1
        };
        let charge = mirror_bytes(&lengths, checked)
            .ok_or_else(|| GoalError::Invalid("mirror charge overflow".into()))?;
        let repaired = if mode == "repair" {
            ranges.min(lengths.len() - 1).saturating_sub(1)
        } else {
            0
        };
        let written = lengths[1..1 + repaired].iter().sum::<u64>();
        let options = enabled.then(|| json!({"interval_ms":interval,"max_bytes":u64::MAX}));
        let work = number_in(s, "work_us")?;
        let max = number_in(s, "max_work_us")?;
        ensure(
            (enabled || checked == 0)
                && max <= work
                && work <= max.saturating_mul(checked)
                && s == &json!({
                    "store_id":self.study.id,"head":head,"external_through":inv.transactions,
                    "external_ranges":inv.ranges,"external_bytes":inv.object_bytes,"options":options,
                    "through":through,"ranges":ranges,"bytes":prefix,"passes":checked/inv.ranges,
                    "pending":enabled && checked<inv.ranges,"limited":false,"checked_ranges":checked,
                    "primary_read_bytes":charge,"mirror_read_bytes":charge,"written_bytes":written,
                    "created":0,"repaired_primary":repaired,"repaired_mirror":0,"work_us":work,"max_work_us":max
                }),
            "live protection disagrees with independently inventoried bytes or pass order",
        )?;
        Ok(checked)
    }

    fn launch(
        &self,
        root: &Path,
        primary: &Path,
        name: &str,
        mode: &str,
        interval: u64,
    ) -> Result<(Service, Connection)> {
        let case = self.study.case;
        let log = case.dir.join(format!("{name}.log"));
        let socket = case.sockets.socket(name)?;
        let config = ServiceOptions {
            group_size: 1,
            serial: false,
            max_clients: 4,
            maintenance: None,
            partition: None,
            tier: Some((
                primary.to_path_buf(),
                Tier {
                    paused: true,
                    ..Default::default()
                },
            )),
            tier_read: Some("frame".into()),
            tier_cache_bytes: None,
        };
        let service = if mode == "off" {
            Service::start(case.bin.path(), root, &socket, config, &log, case.deadline)?
        } else {
            Service::start_mirrored(
                case.bin.path(),
                root,
                &socket,
                config,
                MirrorBinding {
                    dir: &self.study.objects,
                    options: MirrorOptions {
                        interval_ms: Some(interval),
                        max_bytes: None,
                    },
                },
                &log,
                case.deadline,
            )?
        };
        ensure(
            service.ready().store_id == self.study.id,
            "unexpected protection store",
        )?;
        let connection = Connection::connect(&socket, case.deadline)?;
        Ok((service, connection))
    }

    pub(super) fn foreground(
        &self,
        repetition: usize,
        mode: &'static str,
        interval: u64,
    ) -> Result<Foreground> {
        let name = format!("live-{repetition}-{mode}");
        let case = self.study.case;
        let id = self.study.id;
        let root = self.clone_catalog(&name)?;
        let primary = fresh_work(&case.dir.join(format!("{name}-objects")))?;
        for (i, (file, _)) in self.inv.objects.iter().enumerate() {
            if mode != "repair" || i == 0 || i + 1 == self.inv.objects.len() {
                let source = self.study.objects.join(file);
                let dest = primary.join(file);
                fs::copy(&source, &dest)?;
                ensure(
                    sha256_file(&source)? == sha256_file(&dest)?,
                    "initial range copy differs",
                )?;
            }
        }
        let (mut service, mut c) = self.launch(&root, &primary, &name, mode, interval)?;
        let open_us = service.readiness().as_micros() as u64;
        let plan = case.plan;
        let seed = plan.operations as u64;
        let pin = c.pin(Some(seed))?;
        ensure(
            pin.store_id == id
                && pin.branch == "main"
                && pin.branch_id == id
                && pin.sequence == seed,
            "wrong historical cut",
        )?;
        let initial = c.tier_mirror()?;
        let checked_before = self.verify_status(&initial, mode, seed, interval)?;
        let mut commits = Vec::new();
        let mut points = Vec::new();
        let mut point_bytes = 0;
        let start = Instant::now();
        for i in 0..plan.operations {
            let req = plan.commit(1, i);
            let t = Instant::now();
            let receipt = c.commit(&req)?;
            commits.push(micros(t));
            ensure(
                receipt.store_id == id
                    && receipt.sequence == seed + i as u64 + 1
                    && receipt.events == 1,
                "live write returned an incorrect receipt",
            )?;
            let j = if i % 2 == 0 {
                0
            } else {
                self.inv.transactions as usize - 1
            };
            let key = plan.entity(0, j);
            let t = Instant::now();
            let point = c.point(&pin, &key)?;
            points.push(micros(t));
            ensure(
                point.is_some_and(|p| {
                    matches_point(&p, id, j as u64 + 1, &key, &plan.payload(0, j))
                }),
                "wrong pinned answer during live repair",
            )?;
            point_bytes += self.inv.sizes[j].0;
        }
        let elapsed_us = micros(start).max(1);
        let drain = Instant::now();
        let mut mirror = c.tier_mirror()?;
        let head = 2 * seed;
        let checked_after = self.verify_status(&mirror, mode, head, interval)?;
        ensure(checked_after >= checked_before, "mirror checks rewound")?;
        let repaired_during =
            number_in(&mirror, "repaired_primary")? - number_in(&initial, "repaired_primary")?;
        let written_after = number_in(&mirror, "written_bytes")?;
        let deadline = case.deadline.min(drain + Duration::from_secs(120));
        let mut prior = checked_after;
        while mirror["pending"] == true {
            until(deadline)?;
            mirror = c.tier_mirror()?;
            let now = self.verify_status(&mirror, mode, head, interval)?;
            ensure(now >= prior, "mirror verification rewound")?;
            prior = now;
        }
        let drain_us = micros(drain);
        let missing_bytes_after = number_in(&mirror, "written_bytes")? - written_after;
        let reads = Status::parse(c.tier_reads()?)?;
        ensure(
            reads.store_id == id.0
                && reads.head == head
                && reads.through == self.inv.transactions
                && reads.frame_reads == seed
                && reads.frame_bytes == point_bytes
                && reads.whole_reads == 0
                && reads.built_ranges == 0
                && reads.mode == "frame",
            "repair traffic leaked into point accounting or changed proof coverage",
        )?;
        let retry = c.commit(&plan.commit(0, 0))?;
        ensure(
            retry.store_id == id && retry.sequence == 1 && retry.events == 1,
            "lost retry after repair",
        )?;
        case.history(&mut c, id, 0, 0)?;
        let after = Status::parse(c.tier_reads()?)?;
        ensure(
            after.durable() == reads.durable()
                && after.whole_bytes >= 2 * self.inv.object_bytes
                && after.frame_reads == seed + 1
                && after.frame_bytes == point_bytes + self.inv.sizes[0].0,
            "incomplete audit, retry or feed replay",
        )?;
        case.stop(&mut service, &mut c)?;
        let allocated_primary_bytes = self.inventory(&primary)?;
        Ok(Foreground {
            mode,
            repetition,
            open_us,
            elapsed_us,
            commits_per_s: seed as f64 * 1e6 / elapsed_us as f64,
            commit: summarize("commit", &commits),
            point: summarize("point", &points),
            point_bytes,
            checked_before,
            checked_after,
            repaired_during,
            missing_bytes_after,
            drain_us,
            mirror,
            replay_bytes: after.whole_bytes,
            catalog_bytes: root.join("store.qdb").metadata()?.len(),
            allocated_primary_bytes,
        })
    }
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut v: Vec<_> = values.collect();
    v.sort_by(f64::total_cmp);
    (v[v.len() / 2] + v[(v.len() - 1) / 2]) / 2.0
}

pub(super) fn medians(samples: &[Foreground], offline: &[Recovery]) -> Value {
    let mut report = json!({});
    for mode in ["off", "verify", "repair"] {
        let rows = || samples.iter().filter(|s| s.mode == mode);
        report[mode] = json!({
            "commits_per_s":median(rows().map(|s|s.commits_per_s)),
            "commit_p95_us":median(rows().map(|s|s.commit.p95_us as f64)),
            "point_p95_us":median(rows().map(|s|s.point.p95_us as f64)),
            "checked_during":median(rows().map(|s|(s.checked_after-s.checked_before) as f64)),
            "repaired_during":median(rows().map(|s|s.repaired_during as f64)),
            "missing_bytes_after":median(rows().map(|s|s.missing_bytes_after as f64)),
            "drain_us":median(rows().map(|s|s.drain_us as f64)),
            "repaired_primary":median(rows().map(|s|s.mirror["repaired_primary"].as_u64().expect("checked") as f64)),
        });
    }
    for mode in ["separate", "shared"] {
        let rows = || offline.iter().filter(|s| s.mode == mode);
        report[mode] = json!({
            "elapsed_us":median(rows().map(|s|(s.verification_us+s.recovery_us) as f64)),
            "read_bytes":median(rows().map(|s|s.total_read_bytes as f64)),
            "written_bytes":median(rows().map(|s|s.written_bytes as f64)),
        });
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn complete_and_incomplete_sweeps_use_actual_object_lengths() {
        assert_eq!(mirror_bytes(&[360, 412, 514], 0), Some(0));
        assert_eq!(mirror_bytes(&[360, 412, 514], 3), Some(1286));
        assert_eq!(mirror_bytes(&[360, 412, 514], 8), Some(3344));
        assert_eq!(mirror_bytes(&[360, 412, 514], u64::MAX), None);
    }
}
