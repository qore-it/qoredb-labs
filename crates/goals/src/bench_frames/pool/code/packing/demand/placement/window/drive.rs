use super::*;
use crate::bench_server::placement::Status as Sealed;
use std::sync::Barrier;

struct Driver<'a> {
    shape: Option<&'a extents::Shape>,
    page: usize,
    case: &'a Case<Partition>,
    id: StoreId,
    schedule: &'a Schedule,
    pool: &'a Path,
    catalog: &'a Path,
    history: &'a History,
}

#[derive(Serialize, Default)]
pub(super) struct Growth {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub transfers: Vec<Value>,
    pub epochs: Vec<Value>,
    pub protection_us: Vec<u64>,
    pub max_local_bytes: u64,
    pub restart_us: u64,
    pub reload_us: u64,
    pub prepare_us: u64,
    pub planning_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
    pub process_ticks: Option<u64>,
    pub overlaps: usize,
    pub commit_us: Vec<u64>,
    pub point_us: Vec<u64>,
    pub replay: Vec<Value>,
    pub replay_us: u64,
    pub replay_bytes: u64,
}

impl Growth {
    fn collect_cpu(&mut self, pid: u32) {
        self.process_ticks = self
            .process_ticks
            .and_then(|n| n.checked_add(live::cpu(pid)?));
    }
}

impl Driver<'_> {
    fn start(&self, paused: bool, tag: &str) -> Result<(Service, Connection)> {
        let case = self.case;
        let mode = self.schedule.mode;
        let opts = ServiceOptions {
            max_clients: 4,
            serial: false,
            group_size: 1,
            maintenance: None,
            partition: Some(case.policy.clone()),
            tier: Some((
                self.pool.to_owned(),
                Tier {
                    interval_ms: if paused { 25 } else { 1 },
                    paused,
                },
            )),
            tier_read: Some("frame".into()),
            tier_cache_bytes: None,
        };
        let server = if let Some(e) = self.shape {
            Service::start_extents(
                case.bin.path(),
                self.catalog,
                &case.sockets.socket(mode)?,
                opts,
                crate::bench_server::process::ExtentBinding {
                    width: Some(e.width),
                    mode: Some(mode),
                    packing: Some("planned"),
                    shared: true,
                    scrub_ms: None,
                    batch: 1,
                    lanes: 1,
                    reflink: false,
                },
                &case.dir.join(format!("extent-{mode}-{tag}.log")),
                case.deadline,
            )?
        } else {
            Service::start_placement(
                case.bin.path(),
                self.catalog,
                &case.sockets.socket(mode)?,
                opts,
                PlacementBinding {
                    mode,
                    packing: Some("planned"),
                    shared: true,
                },
                &case.dir.join(format!("{mode}-{tag}.log")),
                case.deadline,
            )?
        };
        let ready = server.ready();
        ensure(
            ready.store_id == self.id
                && ready.code_placement.as_deref() == Some(mode)
                && ready.frame_packing.as_deref() == Some("planned")
                && ready.tier_code == Some(true)
                && ready.share_proofs == Some(true),
            "window binding mismatch",
        )?;
        let peer = Connection::connect(server.socket(), case.deadline)?;
        Ok((server, peer))
    }

    fn wait(&self, c: &mut Connection, end: usize, paused: bool) -> Result<tier::Status> {
        let stop = self
            .case
            .deadline
            .min(Instant::now() + Duration::from_secs(90));
        loop {
            let tier = tier::Status::parse(c.tier()?)?;
            ensure(
                tier.store_id == self.id.0
                    && tier.head == ((end + 1) * WIDTH) as u64
                    && tier.sealed_partitions <= end as u64
                    && tier.options.is_some_and(|t| t.paused == paused),
                "unexpected sealed head or pause mode",
            )?;
            if tier.sealed_partitions == end as u64
                && !tier.pending
                && (paused || tier.partitions == end as u64)
            {
                return Ok(tier);
            }
            until(stop)?;
        }
    }

    fn round(
        &self,
        c: &mut Connection,
        reader: &mut Connection,
        r: usize,
        g: &mut Growth,
    ) -> Result<Instant> {
        let h = self.history;
        let first = (r + 1) * WIDTH;
        let gate = Barrier::new(2);
        let (points, writes) = std::thread::scope(|scope| -> Result<_> {
            let past = scope.spawn(|| {
                gate.wait();
                (first - WIDTH..first)
                    .map(|i| h.timed_point(reader, self.id, i))
                    .collect::<Result<Vec<_>>>()
            });
            gate.wait();
            let writes = (first..first + WIDTH - 1)
                .map(|i| live::commit(c, h, self.id, i))
                .collect::<Result<Vec<_>>>()?;
            let points = past
                .join()
                .map_err(|_| GoalError::Invalid("window reader panicked".into()))??;
            Ok((points, writes))
        })?;
        for (a, b, us) in points {
            g.overlaps += usize::from(writes.iter().any(|&(x, y, _)| x < b && a < y));
            g.point_us.push(us);
        }
        g.commit_us.extend(writes.iter().map(|w| w.2));
        let (trigger, _, us) = live::commit(c, h, self.id, first + WIDTH - 1)?;
        g.commit_us.push(us);
        Ok(trigger)
    }

    fn epoch(&self, start: usize, end: usize, g: &mut Growth) -> Result<()> {
        let s = self.schedule;
        let paused = s.backlog > 1;
        let head = (end + 1) * WIDTH;
        let load = Instant::now();
        let (mut server, mut c) = self.start(paused, &format!("load-{start}"))?;
        let reload = if start == 0 { 0 } else { micros(load) };
        g.reload_us += reload;
        ensure(
            c.code_placement()? == s.layout(start, (start + 1) * WIDTH),
            "restart changed the protected prefix",
        )?;
        s.counters(&c.code_window()?, start, start, (start + 1) * WIDTH)?;
        if let Some(e) = self.shape {
            ensure(
                c.code_extents()? == e.layout(self.id, (start + 1) * WIDTH, start, s),
                "restart changed extent coverage",
            )?;
        }
        let mut reader = Connection::connect(server.socket(), self.case.deadline)?;
        let mut triggers = Vec::new();
        for i in start..end {
            let trigger = self.round(&mut c, &mut reader, i, g)?;
            if paused {
                triggers.push(trigger);
            } else {
                self.wait(&mut c, i + 1, false)?;
                g.protection_us.push(micros(trigger));
                ensure(
                    c.code_placement()? == s.layout(i + 1, (i + 2) * WIDTH),
                    "single-step assignment changed",
                )?;
                s.counters(&c.code_window()?, 0, i + 1, (i + 2) * WIDTH)?;
            }
        }
        drop(reader);
        let ready = self.wait(&mut c, end, paused)?;
        let sealed = Sealed::parse(c.call(json!({"op":"partitions"}))?)?;
        ensure(
            sealed.store_id == self.id.0
                && sealed.head == head as u64
                && sealed.through == (end * WIDTH) as u64
                && sealed.batches == (end - start) as u64
                && !sealed.pending
                && sealed.options.as_ref() == Some(&self.case.policy)
                && sealed.packed_frame_bytes + sealed.directory_bytes
                    == s.lengths[..end].iter().sum::<u64>(),
            "sealed history differs from the planned control",
        )?;
        let mut restart = 0;
        let local = if paused {
            let bytes = s.lengths[start..end].iter().sum::<u64>();
            ensure(
                ready.partitions == start as u64
                    && ready.moves == 0
                    && ready.file_bytes + bytes
                        == sealed.packed_frame_bytes + sealed.directory_bytes
                    && c.code_placement()? == s.layout(start, head),
                "paused tier transferred data",
            )?;
            s.counters(&c.code_window()?, start, start, head)?;
            g.collect_cpu(server.pid());
            let before = Instant::now();
            self.case.stop(&mut server, &mut c)?;
            (server, c) = self.start(false, &format!("drain-{start}"))?;
            restart = micros(before);
            let mut prior = start;
            while prior < end {
                let row = c.code_placement()?;
                let at = row["external_ranges"].as_u64().unwrap_or(u64::MAX) as usize;
                ensure(
                    (prior..=end).contains(&at)
                        && row == s.layout(at, head)
                        && self.shape.is_none_or(|e| e.boundary(at)),
                    "invalid prefix observed during protection",
                )?;
                g.protection_us.extend(
                    triggers[prior - start..at - start]
                        .iter()
                        .copied()
                        .map(micros),
                );
                prior = at;
                if prior < end {
                    until(self.case.deadline.min(before + Duration::from_secs(90)))?;
                }
            }
            bytes
        } else {
            *s.lengths.iter().max().expect("nonempty history")
        };
        let active = self.wait(&mut c, end, false)?;
        let observed = c.code_window()?;
        s.counters(&observed, start, end, head)?;
        let final_layout = c.code_placement()?;
        let media = c.tier_code()?;
        let proof = Status::parse(c.tier_reads()?)?;
        let n = end - start;
        let written = 4 * s.lengths[start..end]
            .iter()
            .map(|h| h.div_ceil(2))
            .sum::<u64>();
        let planner = observed["planning_us"]
            .as_u64()
            .expect("validated planning time");
        let files = if let Some(e) = self.shape {
            ensure(
                c.code_extents()? == e.layout(self.id, head, end, s),
                "extent census differs from verified lengths",
            )?;
            let workers = c.code_workers()?;
            e.verify_transfer(&workers, s, self.id, start, end)?;
            g.transfers.push(workers);
            e.files(start, end)
        } else {
            4 * n as u64
        };
        ensure(
            active.moves == n as u64
                && active.moved_transactions == (n * WIDTH) as u64
                && active.reused_bytes == 0
                && active.written_bytes == s.lengths[start..end].iter().sum::<u64>()
                && active.file_bytes == s.lengths[..end].iter().sum::<u64>()
                && active.prepare_us >= planner
                && proof.through == active.through
                && proof.mode == "frame"
                && proof.built_ranges == n as u64
                && proof.built_transactions == (n * WIDTH) as u64
                && proof.backfill_bytes == 0
                && media["created"] == files
                && media["reused"] == 0
                && media["written_bytes"] == written
                && media["readback_bytes"] == written
                && final_layout == s.layout(end, head),
            "transfer, readback, proof or placement charge mismatch",
        )?;
        g.max_local_bytes = g.max_local_bytes.max(local);
        g.restart_us += restart;
        g.planning_us += planner;
        g.prepare_us += active.prepare_us;
        g.writer_us += active.writer_us;
        g.max_writer_us = g.max_writer_us.max(active.max_writer_us);
        g.collect_cpu(server.pid());
        g.epochs.push(
            json!({"start":start,"end":end,"paused":paused,"before":ready,
            "sealed":sealed,"restart_us":restart,"reload_us":reload,"local_bytes":local,"transfer":active,
            "code_window":observed,"placement":final_layout,"media":media}),
        );
        if end == s.lengths.len() {
            self.check_replay(&mut c, g)?;
            self.history.verify(&mut c, self.id)?;
        }
        self.case.stop(&mut server, &mut c)
    }

    fn check_replay(&self, c: &mut Connection, g: &mut Growth) -> Result<()> {
        let s = self.schedule;
        let before = c.tier_code()?;
        let n = s.lengths.len();
        let mut checked = 0;
        let t = Instant::now();
        for a in (0..n).step_by(self.page) {
            let b = (a + self.page).min(n);
            let page = c.call(json!({"op":"code_replay","after":a*WIDTH,"ranges":self.page}))?;
            while checked < b
                && checked + usize::from(s.widths.get(checked).copied().unwrap_or(1)) <= b
            {
                checked += 1;
            }
            let bytes =
                (oracle::PROOF + if self.shape.is_some() { 76 } else { 0 }) * (b - a) as u64;
            let wanted = json!({"store_id":self.id,"mode":s.mode,"external_ranges":n,"external_through":n*WIDTH,
                "after":a*WIDTH,"through":b*WIDTH,"ranges":b-a,"checked_ranges":checked,"pending_ranges":b-checked,
                "record_bytes":bytes,"lookahead_ranges":0,"lookahead_bytes":0,"next":(b<n).then_some(b*WIDTH)});
            ensure(
                page == wanted,
                "paged replay read beyond its horizon or omitted a decision",
            )?;
            g.replay_bytes += bytes;
            g.replay.push(page);
        }
        g.replay_us = micros(t);
        ensure(
            checked == n && before == c.tier_code()?,
            "catalog replay changed media counters or omitted a suffix",
        )
    }
}

pub(super) fn run(
    study: &Study<'_>,
    id: StoreId,
    schedule: &Schedule,
    pool: &Path,
    catalog: &Path,
    shape: Option<&extents::Shape>,
) -> Result<Growth> {
    let d = Driver {
        shape,
        page: study.page,
        case: study.case,
        id,
        schedule,
        pool,
        catalog,
        history: study.history,
    };
    let mut g = Growth {
        process_ticks: Some(0),
        ..Growth::default()
    };
    let n = schedule.lengths.len();
    let step = if schedule.backlog == 1 {
        n
    } else {
        schedule.backlog
    };
    for i in (0..n).step_by(step) {
        d.epoch(i, (i + step).min(n), &mut g)?;
    }
    ensure(
        g.protection_us.len() == n
            && g.commit_us.len() == n * WIDTH
            && g.point_us.len() == n * WIDTH,
        "missing observations under growth",
    )?;
    Ok(g)
}
