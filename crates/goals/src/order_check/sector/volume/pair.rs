//! Reconstruct D058 independently of the two-worker publisher.
use super::*;
use cost::pair::{self as price, Sample};
use custody::Monitor;
use overlap::{Layout, State, refusal};
use wire::pair::{self as trial, Cut, Round, Worker};
mod incidents;

const ROLES: [[usize; 2]; 4] = [[1, 2], [0, 3], [4, 0], [2, 0]];

fn marks<const N: usize>(
    start: u64,
    marks: &[(String, u64)],
    order: [&str; N],
    end: u64,
) -> Result<()> {
    require(
        CLOCK.contains(&start)
            && CLOCK.contains(&end)
            && start < end
            && marks.iter().map(|v| v.0.as_str()).eq(order)
            && marks.windows(2).all(|p| p[0].1 < p[1].1)
            && marks.iter().all(|m| start < m.1 && m.1 < end),
        "pair timing: phase order",
    )
}

pub(super) fn charge(layout: &Layout, r: usize) -> [u64; 2] {
    let book = if r < 3 { layout.keys + layout.root } else { 0 };
    let donor = 3 * layout.pack + layout.root + if r < 3 { layout.keys } else { 0 };
    [donor + layout.pack + book, layout.pack + book]
}

pub(super) fn worker(
    x: &Layout,
    w: &Worker,
    mask: u8,
    id: Option<[u64; 2]>,
    layers: usize,
) -> Result<u64> {
    let donors = (0..5)
        .filter(|&r| r != w.role && mask & (1 << r) == 0)
        .take(3)
        .collect::<Vec<_>>();
    require(w.donors.as_slice() == donors, "pair schedule: donor set")?;
    require(
        w.old.is_some() == (mask & (1 << w.role) == 0)
            && w.staged.iter().all(|v| *v != 0)
            && w.old.is_none_or(|old| {
                old[0] == w.staged[0]
                    && old[1] > 0
                    && old != w.staged
                    && id.is_none_or(|prior| prior == old)
            }),
        "pair identity: prior or staged",
    )?;
    let k = if w.role < 3 { x.keys } else { 0 };
    require(
        w.table as u64 == k
            && w.pack as u64 == x.pack
            && w.root as u64 == x.root
            && w.io == charge(x, w.role),
        "pair bytes: worker charge",
    )?;
    marks(
        w.start_ns,
        &w.marks,
        ["Built", "Staged", "Reading", "Checked"],
        w.ready_ns,
    )?;
    let direct = 4 * x.pack + 2 * k;
    let calls = 4 * x.pack.div_ceil(65536) + 2 * k.div_ceil(65536);
    counters::compare(&w.before, &w.after, layers, direct, calls)?;
    let extra = w.after.task_bytes - w.before.task_bytes - direct;
    require(
        extra < x.keys.min(x.pack),
        "pair replay: repeated worker traffic",
    )?;
    Ok(extra)
}

pub(super) fn combined(
    workers: &[Worker; 2],
    io: &Monitor<'_>,
    next: &data::Counters,
) -> Result<()> {
    let direct = workers
        .iter()
        .map(|w| 4 * w.pack as u64 + 2 * w.table as u64)
        .sum::<u64>();
    require(
        next.layers.len() == io.layers,
        "sector counter: missing selection layer",
    )?;
    for i in 0..io.layers {
        let first = workers[0].before.layers[i]
            .sectors
            .min(workers[1].before.layers[i].sectors);
        let last = workers[0].after.layers[i]
            .sectors
            .max(workers[1].after.layers[i].sectors);
        require(
            io.previous
                .is_none_or(|prev| prev.layers[i].sectors <= first)
                && last <= next.layers[i].sectors,
            "sector counter: worker outside selection interval",
        )?;
        require(
            last.checked_sub(first)
                .and_then(|x| x.checked_mul(512))
                .is_some_and(|n| n >= direct),
            "sector counter: paired physical shortfall",
        )?;
    }
    Ok(())
}

struct Audit<'a> {
    layout: &'a Layout,
    current: State,
    installed: [[Option<[u64; 2]>; 5]; 2],
    shared: bool,
}

impl Audit<'_> {
    fn cut<'a>(
        &mut self,
        c: &'a Cut,
        workers: &[Worker; 2],
        io: &mut Monitor<'a>,
        ids: &mut [Option<[u64; 2]>; 2],
    ) -> Result<u64> {
        let prior = self.layout.answer(self.current.masks[0]);
        let mut removed = 0;
        let turn = self.current.number + 1;
        for (j, w) in workers.iter().enumerate() {
            if c.mask & (1 << j) == 0 {
                continue;
            }
            if w.old.is_some() {
                removed += if w.role < 3 { 3 } else { 1 };
            }
            ids[j] = Some(w.staged);
            self.installed[j][w.role] = ids[j];
            self.current.advance(j, w.role);
        }
        self.current.number = turn;
        require(
            c.masks == self.current.masks && c.banks == self.current.banks,
            "pair schedule: selection",
        )?;
        require(
            c.installed == *ids
                && c.selected_sha256 == sha256_hex(&self.layout.page(&self.current)),
            "pair identity: selected file or marker",
        )?;
        require(
            c.io == [8192, 4096] && c.retired == removed,
            "pair bytes: selector or retirement",
        )?;
        marks(
            c.start_ns,
            &c.marks,
            [
                "Staged",
                "Draining",
                "Locked",
                "Published",
                "Serving",
                "Collected",
            ],
            c.end_ns,
        )?;
        let drain = c.marks[1].1;
        require(
            drain < c.held_end_ns
                && c.held_end_ns <= c.marks[2].1
                && c.marks[4].1 < c.resume_ns
                && c.resume_ns < c.marks[5].1,
            "pair timing: admission and grant delivery",
        )?;
        let stale = refusal("Stale");
        require(
            c.held == prior
                && c.entry == stale
                && c.stale == stale
                && c.fresh == self.layout.answer(c.masks[0])
                && c.serving == c.fresh,
            "pair grant: selection witnesses",
        )?;
        let bytes = io.measure(&c.before, &c.after, 0, 2)?;
        require(bytes < self.layout.keys, "pair replay: selector storage")?;
        Ok(c.resume_ns - drain)
    }

    fn round<'a>(
        &mut self,
        r: &'a Round,
        index: usize,
        io: &mut Monitor<'a>,
    ) -> Result<(Value, Sample)> {
        let roles = ROLES[index];
        let mut extra = [0; 2];
        for (i, w) in r.workers.iter().enumerate() {
            require(w.volume == i && w.role == roles[i], "pair schedule: target")?;
            extra[i] = worker(
                self.layout,
                w,
                self.current.masks[i],
                self.installed[i][w.role],
                io.layers,
            )?;
        }
        let [a, b] = &r.workers;
        require(
            a.staged[0] == b.staged[0] && a.staged[1] != b.staged[1],
            "pair identity: staged alias",
        )?;
        let together = a.start_ns.max(b.start_ns);
        let first_built = a.marks[0].1.min(b.marks[0].1);
        require(
            together < first_built,
            "pair timing: non-overlapping builds",
        )?;
        let schedule: &[u8] = if self.shared {
            &[3]
        } else if index.is_multiple_of(2) == self.layout.dense {
            &[2, 1]
        } else {
            &[1, 2]
        };
        require(
            r.cuts.iter().map(|c| c.mask).eq(schedule.iter().copied()),
            "pair schedule: cut masks",
        )?;
        combined(&r.workers, io, &r.cuts[0].before)?;
        let both_ready = a.ready_ns.max(b.ready_ns);
        let mut prior = both_ready;
        let mut ids = [a.old, b.old];
        let mut total = 0;
        let mut peak = 0;
        let (mut delivery, mut selector) = (0, 0);
        let mut cuts = vec![];
        for c in &r.cuts {
            require(
                c.start_ns >= prior,
                "pair timing: selection before preparation or cleanup",
            )?;
            let ns = self.cut(c, &r.workers, io, &mut ids)?;
            prior = c.end_ns;
            total += ns;
            peak = peak.max(ns);
            delivery += c.resume_ns - c.start_ns;
            selector += c.end_ns - c.start_ns;
            cuts.push(
                json!({"mask":c.mask,"retired":c.retired,"cut_ns":ns,"marks":c.marks,
                "start_ns":c.start_ns,"resume_ns":c.resume_ns,"held_end_ns":c.held_end_ns,"end_ns":c.end_ns,
                "selected_sha256":c.selected_sha256,"io":c.io,"masks":c.masks,"banks":c.banks}),
            );
        }
        require(
            CLOCK.contains(&r.total_ns) && prior <= r.total_ns,
            "pair timing: incomplete round",
        )?;
        let sample = Sample {
            dense: self.layout.dense,
            shared: self.shared,
            total_ns: r.total_ns,
            cut_ns: total,
            peak_cut_ns: peak,
            delivery_ns: delivery,
            selector_ns: selector,
        };
        let sweeps = self.layout.check_sweeps(
            &r.sweeps,
            self.current.masks,
            io,
            [
                "pair sweep count",
                "pair sweep: answer, coverage or bill",
                "pair timing: sweep",
            ],
        )?;
        let workers = r.workers.each_ref().map(|w| {
            json!({"role":w.role,"donors":w.donors,"io":w.io,
            "start_ns":w.start_ns,"ready_ns":w.ready_ns,"marks":w.marks})
        });
        Ok((
            json!({"workers":workers,"extra_task_bytes":extra,"cuts":cuts,"cut_ns":total,"peak_cut_ns":peak,
            "total_ns":r.total_ns,"overlap_ns":first_built-together,"ready_ns":both_ready,
            "delivery_ns":delivery,"selector_ns":selector,"retire_ns":selector-delivery,
            "ready_gap_ns":a.ready_ns.abs_diff(b.ready_ns),"queue_ns":r.cuts[0].start_ns-both_ready,
            "first_service_ns":r.cuts[0].resume_ns,"both_serving_ns":r.cuts.last().unwrap().resume_ns,
            "sweeps":sweeps}),
            sample,
        ))
    }
}

fn audit(
    root: &Path,
    r: &trial::Report,
    old: &wire::overlap::Report,
    source: &wire::Report,
    prior: &Value,
) -> Result<Value> {
    inventory(root, 3)?;
    let mut seen = BTreeSet::new();
    let mut io = Monitor {
        previous: None,
        layers: r.device.layers.len(),
    };
    let mut samples = vec![];
    let mut histories = vec![];
    for (i, h) in r.histories.iter().enumerate() {
        let base = &old.histories[i];
        require(
            h.dense == base.dense && h.root_sha256 == base.root_sha256 && h.arms.len() == 2,
            "pair source",
        )?;
        let dir = root.join(if h.dense { "scattered" } else { "sparse" });
        inventory(&dir, 2)?;
        let layout = Layout::new(base, source.histories[i].source.domain)?;
        let mut arms = vec![];
        for (j, a) in h.arms.iter().enumerate() {
            require(a.cloned <= 12, "pair source: clones")?;
            require(
                a.shared == (h.dense == (j == 1)) && a.rounds.len() == ROLES.len(),
                "pair schedule: arm",
            )?;
            let mut check = Audit {
                layout: &layout,
                current: State::initial(),
                installed: [[None; 5]; 2],
                shared: a.shared,
            };
            let mut rounds = vec![];
            for (k, round) in a.rounds.iter().enumerate() {
                let (value, sample) = check.round(round, k, &mut io)?;
                rounds.push(value);
                samples.push(sample);
            }
            require(
                a.expired == refusal("Stale") && a.restored == layout.answer(0),
                "pair grant: restart",
            )?;
            require(CLOCK.contains(&a.restart_ns), "pair timing: restart")?;
            let faults = incidents::verify(a, &mut check)?;
            let path = dir.join(if a.shared { "shared" } else { "separate" });
            layout.files(&path, &check.current, &mut seen)?;
            arms.push(json!({"shared":a.shared,"cloned":a.cloned,"rounds":rounds,"restart_ns":a.restart_ns,
                "incidents":faults,"last_turn":check.current.number}));
        }
        histories.push(json!({"dense":h.dense,"arms":arms}));
    }
    let capacity = price::compare(prior, &samples)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-pair/v1","verified":true,"qualification":"none",
        "overlap_sha256":r.overlap_sha256,"histories":histories,"files":seen.len(),"device":r.device,
        "capacity":capacity,"limitations":[
            "Two already-due repairs on one private device. Overlapping intervals do not prove independent throughput. No synthetic promotion.",
            "Interruption, file identities, thread counters and durations are local observations, not power-cut or remote custody evidence.",
            "The volume is the proof boundary. A changed volume invalidates every prepared role on it. No cross-owner or cross-restart grant reuse."
        ]}),
    )
}

pub(super) struct Control {
    pub trial: trial::Report,
    pub overlap: wire::overlap::Report,
    pub source: wire::Report,
    pub receipt: Value,
}

pub(super) fn control(cli: &Cli, root: &Path, raw: &[u8], pin: &str, bin: &str) -> Result<Control> {
    let r: trial::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == trial::SCHEMA
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && r.histories.len() == 2,
        "wrong pair trial",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "overlap")?);
    require(dir.symlink_metadata()?.is_dir(), "missing overlap control")?;
    let bytes = pinned(&dir.join("report.json"), &r.overlap_sha256, 4 << 20)?;
    let (old, source, prior) =
        overlap::control(cli, dir, &bytes, &r.overlap_sha256, "overlap-bin")?;
    let mut out = audit(root, &r, &old, &source, &prior)?;
    out["report_sha256"] = json!(pin);
    Ok(Control {
        trial: r,
        overlap: old,
        source,
        receipt: out,
    })
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let out = control(cli, root, raw, pin, "bin")?.receipt;
    if cli.json {
        // Keep the complete 1,920-case receipt below the report envelope.
        println!("{out}");
    } else {
        println!("Verified paired repair publication · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
