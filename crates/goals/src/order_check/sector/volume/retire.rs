//! D059: reconcile the published cut, the selector release and the actual disk cleanup.
use super::*;
use cost::retire::{self as price, Sample};
use custody::Monitor;
use overlap::{Layout, State, refusal};
use wire::retire as trial;
mod incidents;

const ROLES: [[usize; 2]; 3] = [[0, 3], [1, 2], [4, 0]];

fn apply(state: &mut State, roles: [usize; 2]) {
    for (b, r) in state.banks.iter_mut().zip(roles) {
        *b ^= 1 << r;
    }
    state.number += 1;
}

pub(super) fn ordered(start: u64, marks: &[(String, u64)], end: u64) -> bool {
    CLOCK.contains(&start)
        && CLOCK.contains(&end)
        && start < end
        && marks.windows(2).all(|p| p[0].1 < p[1].1)
        && marks.iter().all(|m| start < m.1 && m.1 < end)
}

fn timing(t: &trial::Event, dense: bool, queued: bool) -> Result<Sample> {
    let c = &t.cut;
    let z = &t.cleanup;
    require(
        c.marks.iter().map(|v| v.0.as_str()).eq([
            "Staged",
            "Draining",
            "Locked",
            "Published",
            "Serving",
        ]) && ordered(c.start_ns, &c.marks, c.end_ns)
            && ordered(z.start_ns, &z.marks, z.done_ns)
            && CLOCK.contains(&t.free_ns)
            && CLOCK.contains(&t.begin_ns),
        "retire timing: selection or cleanup",
    )?;
    let drain = c.marks[1].1;
    require(
        drain < c.held_end_ns
            && c.held_end_ns <= c.marks[2].1
            && c.marks[4].1 < c.resume_ns
            && c.resume_ns < c.end_ns
            && c.end_ns <= t.free_ns
            && if queued {
                t.free_ns <= z.start_ns
            } else {
                c.end_ns <= z.start_ns && z.done_ns <= t.free_ns
            },
        "retire timing: release before service or wrong cleanup order",
    )?;
    let [a, b] = &t.workers;
    require(
        t.begin_ns <= a.start_ns.min(b.start_ns)
            && a.start_ns.max(b.start_ns) < a.marks[0].1.min(b.marks[0].1)
            && a.ready_ns.max(b.ready_ns) <= c.start_ns,
        "retire timing: preparations",
    )?;
    let finish = z.done_ns.max(t.free_ns);
    Ok(Sample {
        dense,
        queued,
        cut_ns: c.resume_ns - drain,
        selector_ns: t.free_ns - c.start_ns,
        cleanup_ns: z.done_ns - z.start_ns,
        occupied_ns: finish - c.start_ns,
        foreground_ns: t.free_ns - t.begin_ns,
        total_ns: finish - t.begin_ns,
    })
}

struct Audit<'a> {
    x: &'a Layout,
    state: State,
    installed: [[Option<[u64; 2]>; 5]; 2],
    queued: bool,
}

impl Audit<'_> {
    fn event<'a>(
        &mut self,
        t: &'a trial::Event,
        index: usize,
        io: &mut Monitor<'a>,
    ) -> Result<(Value, Sample)> {
        let c = &t.cut;
        let mut bytes = 0;
        let mut removed = 0;
        let roles = ROLES[index % 3];
        let mut extra = [0; 2];
        for (i, w) in t.workers.iter().enumerate() {
            let r = roles[i];
            let donors = (0..5).filter(|d| *d != r).take(3);
            require(
                w.volume == i && w.role == r && donors.eq(w.donors),
                "retire schedule: workers",
            )?;
            extra[i] = pair::worker(self.x, w, 0, self.installed[i][r], io.layers)?;
            require(
                Some(t.packs[i]) == w.old && c.installed[i] == Some(w.staged),
                "retire identity: claimed file",
            )?;
            self.installed[i][r] = Some(w.staged);
            removed += if r < 3 { 3 } else { 1 };
            bytes += pair::charge(self.x, r)[1];
        }
        let [a, b] = &t.workers;
        let ids = [t.packs[0], t.packs[1], a.staged, b.staged];
        require(
            ids.iter().all(|id| id[0] == ids[0][0]) && BTreeSet::from(ids).len() == 4,
            "retire identity: alias",
        )?;
        pair::combined(&t.workers, io, &c.before)?;
        apply(&mut self.state, roles);
        require(
            c.mask == 3 && c.masks == [0, 0] && c.banks == self.state.banks,
            "retire schedule: marker",
        )?;
        require(
            c.selected_sha256 == sha256_hex(&self.x.page(&self.state)),
            "retire identity: selection page",
        )?;
        let z = &t.cleanup;
        let phases = ["Claimed", "Released"]
            .into_iter()
            .chain(std::iter::repeat_n("Unlinked", removed))
            .chain(["Synced"]);
        require(
            t.bytes == bytes
                && c.retired == removed
                && z.removed == removed
                && (1..=2).contains(&t.depth)
                && t.replay == "Stale"
                && phases.eq(z.marks.iter().map(|v| v.0.as_str())),
            "retire debt: phase or count",
        )?;
        require(
            c.io == [8192, 4096] && z.io == [0, 0],
            "retire bytes: selector or cleanup",
        )?;
        let sample = timing(t, self.x.dense, self.queued)?;
        let answer = self.x.answer(0);
        let stale = refusal("Stale");
        require(
            c.held == answer
                && c.entry == stale
                && c.stale == stale
                && c.fresh == answer
                && c.serving == answer,
            "retire grant: selection",
        )?;
        let selector_task = io.measure(&c.before, &c.after, 0, 2)?;
        require(
            selector_task < self.x.keys,
            "retire bytes: unexplained table read",
        )?;
        let value = json!({"roles":roles,"banks":c.banks,"selected_sha256":c.selected_sha256,
            "old":t.packs,"installed":c.installed,"bytes":bytes,"files":removed,"depth":t.depth,
            "workers":t.workers.each_ref().map(|w|w.io),"extra_task_bytes":extra,"selector_task":selector_task,
            "selector_io":c.io,"cleanup_io":z.io,"cut_ns":sample.cut_ns,"selector_ns":sample.selector_ns,
            "delivery_ns":c.resume_ns-c.start_ns,"dispatch_ns":z.start_ns-c.end_ns,
            "release_handles_ns":z.marks[1].1-z.marks[0].1,"cleanup_ns":sample.cleanup_ns,
            "occupied_ns":sample.occupied_ns,"foreground_ns":sample.foreground_ns,"total_ns":sample.total_ns});
        Ok((value, sample))
    }

    fn window<'a>(
        &mut self,
        w: &'a trial::Window,
        i: usize,
        io: &mut Monitor<'a>,
        samples: &mut Vec<Sample>,
    ) -> Result<Value> {
        require(w.events.len() == 2, "retire schedule: window")?;
        let mut events = vec![];
        for (j, t) in w.events.iter().enumerate() {
            let (v, s) = self.event(t, 2 * i + j, io)?;
            events.push(v);
            samples.push(s);
        }
        let (a, b) = (&w.events[0], &w.events[1]);
        require(
            CLOCK.contains(&w.total_ns)
                && a.free_ns <= b.begin_ns
                && w.events
                    .iter()
                    .all(|t| t.free_ns.max(t.cleanup.done_ns) <= w.total_ns),
            "retire timing: window bounds",
        )?;
        let sync = a
            .cleanup
            .marks
            .last()
            .ok_or_else(|| bad("retire debt: missing sync"))?
            .1;
        require(
            a.depth == 1
                && w.outstanding == 0
                && if b.depth == 2 {
                    self.queued && a.cleanup.done_ns >= b.cut.resume_ns
                } else {
                    sync <= b.cut.end_ns
                },
            "retire debt: in-flight credit or final drain",
        )?;
        let sweeps = self.x.check_sweeps(
            &w.sweeps,
            [0, 0],
            io,
            [
                "retire sweep count",
                "retire sweep: answer or charge",
                "retire timing: sweep",
            ],
        )?;
        let overlap = a
            .cleanup
            .done_ns
            .min(b.cut.start_ns)
            .saturating_sub(b.begin_ns.max(a.cleanup.start_ns));
        Ok(
            json!({"events":events,"sweeps":sweeps,"total_ns":w.total_ns,"preparation_overlap_ns":overlap,
            "published_while_retiring":b.cut.marks[3].1<a.cleanup.done_ns && a.cleanup.start_ns<b.cut.marks[3].1}),
        )
    }
}

fn audit(dir: &Path, r: &trial::Report, old: &pair::Control) -> Result<Value> {
    inventory(dir, 3)?;
    let mut seen = BTreeSet::new();
    let mut io = Monitor {
        previous: None,
        layers: r.device.layers.len(),
    };
    let mut samples = vec![];
    let mut histories = vec![];
    for (i, h) in r.histories.iter().enumerate() {
        let base = &old.trial.histories[i];
        require(
            h.dense == base.dense && h.root_sha256 == base.root_sha256 && h.arms.len() == 2,
            "retire source",
        )?;
        let root = dir.join(if h.dense { "scattered" } else { "sparse" });
        inventory(&root, 2)?;
        let x = Layout::new(
            &old.overlap.histories[i],
            old.source.histories[i].source.domain,
        )?;
        let mut arms = vec![];
        for (j, a) in h.arms.iter().enumerate() {
            require(a.cloned <= 22, "retire source: clone count")?;
            require(
                a.queued == (h.dense == (j == 0)) && a.windows.len() == 3,
                "retire schedule: arm",
            )?;
            let state = State {
                masks: [0, 0],
                banks: [0, 0],
                number: 0,
            };
            let mut audit = Audit {
                x: &x,
                state,
                installed: [[None; 5]; 2],
                queued: a.queued,
            };
            let mut windows = vec![];
            for (k, w) in a.windows.iter().enumerate() {
                windows.push(audit.window(w, k, &mut io, &mut samples)?);
            }
            require(
                a.expired == refusal("Stale") && a.restored == x.answer(0),
                "retire grant: restart",
            )?;
            require(CLOCK.contains(&a.restart_ns), "retire timing: restart")?;
            let incidents = incidents::verify(a, &x, &mut audit.state)?;
            let path = root.join(if a.queued { "queued" } else { "inline" });
            x.files(&path, &audit.state, &mut seen)?;
            arms.push(json!({"queued":a.queued,"cloned":a.cloned,"windows":windows,"restart_ns":a.restart_ns,
                "incidents":incidents,"last_turn":audit.state.number}));
        }
        histories.push(json!({"dense":h.dense,"arms":arms}));
    }
    Ok(
        json!({"schema":"qoredb-goals/verify-retire/v1","verified":true,"qualification":"none",
        "pair_sha256":r.pair_sha256,"device":r.device,"histories":histories,"files":seen.len(),
        "capacity":price::compare(&old.receipt,&samples)?,
        "limitations":[
            "One pair preparer, two retirement claims, one exclusive local XFS owner. No distributed, power-cut or sustained throughput evidence.",
            "Natural overlap is timed separately from deliberately stalled cleanup. Pins, identities, hooks and counters are not attestations.",
            "A cleanup ticket is neither a grant nor recovery authority. Restart requires a trusted selected marker and full reacquisition."
        ]}),
    )
}

pub(super) fn control(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
    bin: &str,
) -> Result<(pair::Control, Value)> {
    let r: trial::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == trial::SCHEMA
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && r.histories.len() == 2,
        "wrong retire trial",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "pair")?);
    require(dir.symlink_metadata()?.is_dir(), "missing pair control")?;
    let previous = pinned(&dir.join("report.json"), &r.pair_sha256, 4 << 20)?;
    let old = pair::control(cli, dir, &previous, &r.pair_sha256, "pair-bin")?;
    let mut out = audit(root, &r, &old)?;
    out["report_sha256"] = json!(pin);
    Ok((old, out))
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let (_, out) = control(cli, root, raw, pin, "bin")?;
    if cli.json {
        println!("{out}");
    } else {
        println!("Verified bounded retirement · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
