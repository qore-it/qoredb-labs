//! Reconstruct D060 from the chosen banks, not the producer's recovery bill.
use super::*;
use custody::Monitor;
use overlap::{Layout, State, refusal};
use wire::admit::{self as trial, Case, Case::*, Episode, Id, Slot};
use wire::pair::Worker;

mod cuts;

const ROLES: [[usize; 2]; 3] = [[0, 3], [1, 2], [4, 0]];

struct Replay<'a> {
    x: &'a Layout,
    state: State,
    current: [Option<Id>; 6],
    split: bool,
}

impl Replay<'_> {
    fn workers<'a>(&self, e: &'a Episode, io: &mut Monitor<'a>) -> Result<u64> {
        let mut ids = BTreeSet::new();
        let mut extra = 0;
        let mut end = 0;
        for (j, w) in e.workers.iter().enumerate() {
            require(
                w.volume == j % 2 && w.role == ROLES[j / 2][j % 2],
                "admit schedule: target",
            )?;
            let residual = pair::worker(self.x, w, 0, self.current[j], io.layers)?;
            require(w.start_ns > end, "admit schedule: sequential proof")?;
            end = w.ready_ns;
            let old = w
                .old
                .ok_or_else(|| bad("pair identity: missing live role"))?;
            require(
                ids.insert(old) && ids.insert(w.staged) && old[0] == e.workers[0].staged[0],
                "admit schedule: overlapping identity",
            )?;
            if let Some(last) = io.previous {
                counters::compare(last, &w.before, io.layers, 0, 0)?;
            }
            io.previous = Some(&w.after);
            extra = extra.max(residual);
        }
        match (e.case, e.changed) {
            (Replaced, Some(id)) => require(
                id[0] == e.workers[4].staged[0] && id[1] != 0 && !ids.contains(&id),
                "admit change: replacement",
            )?,
            (Donor, Some(id)) => require(id == e.workers[0].staged, "admit change: donor")?,
            (Replaced | Donor, _) | (_, Some(_)) => {
                return Err(bad("admit change: wrong perturbation"));
            }
            _ => {}
        }
        Ok(extra)
    }

    fn slots(
        &self,
        e: &Episode,
        after: bool,
        reaped_b: bool,
        selected_c: bool,
    ) -> Result<Vec<Slot>> {
        let mut out = vec![];
        for (j, w) in e.workers.iter().enumerate() {
            if after && reaped_b && j / 2 == 1 {
                continue;
            }
            let mut bytes = pair::charge(self.x, w.role)[1];
            let mut files = if w.role < 3 { 3 } else { 1 };
            if after && e.case == Failed && j == 0 {
                // The first sorted name is 0.keys.
                bytes -= self.x.keys;
                files -= 1;
            }
            let pack = if j < 4 || (after && selected_c) {
                w.old.ok_or_else(|| bad("admit debt: old pack"))?
            } else if after && j == 4 && e.case == Replaced {
                e.changed.ok_or_else(|| bad("admit change: substitute"))?
            } else {
                w.staged
            };
            let bank = 1 - ((self.state.banks[w.volume] >> w.role) & 1);
            out.push(Slot {
                volume: w.volume,
                role: w.role,
                bank,
                pack,
                files,
                bytes,
            });
        }
        out.sort_by_key(|v| (v.volume, v.role));
        Ok(out)
    }

    fn episode<'a>(&mut self, e: &'a Episode, case: Case, io: &mut Monitor<'a>) -> Result<Value> {
        let control = case == Control;
        let last = !matches!(case, Control | Waiting);
        let reaped_b = last && (self.split || matches!(case, Replaced | Donor | Failed));
        let selected_c = matches!(case, Resume | Published | Serving);
        require(
            e.case == case
                && e.workers.len() == if control { 4 } else { 6 }
                && e.attempts.len() == 2 + usize::from(self.split) + usize::from(last),
            "admit schedule: episode",
        )?;
        require(
            e.conflict == "Unavailable"
                && e.third == if control { "Unavailable" } else { "Admitted" }
                && e.fourth
                    == if self.split && case == Resume {
                        "Admitted"
                    } else {
                        "Unavailable"
                    },
            "admit gate: conflict or limits",
        )?;
        let residual = self.workers(e, io)?;
        self.cut(&e.attempts[0], &e.workers[..2], 0, 1, Resume)?;
        self.cut(&e.attempts[1], &e.workers[2..4], 1, 2, Resume)?;
        if self.split {
            self.cut(&e.attempts[2], &e.workers[4..], 2, 2, Waiting)?;
        }
        let peak = self.slots(e, false, false, false)?;
        require(e.peak == peak, "admit peak: inactive bank inventory")?;
        cuts::cleanup(e, reaped_b)?;
        if last {
            let depth = 2 - usize::from(reaped_b) + usize::from(case == Resume);
            self.cut(
                &e.attempts[2 + usize::from(self.split)],
                &e.workers[4..],
                2,
                depth,
                case,
            )?;
        }
        let debt = self.slots(e, true, reaped_b, selected_c)?;
        require(e.debt == debt, "admit debt: inactive bank inventory")?;
        let recovered = debt.iter().map(|s| s.files).sum::<usize>();
        let mut traffic = [0u64; 2];
        let mut wasted = [0u64; 2];
        let mut installed = vec![];
        for (j, w) in e.workers.iter().enumerate() {
            let selected = j < 4 || selected_c;
            let id = if selected { Some(w.staged) } else { w.old };
            self.current[j] = id;
            installed.push(id.ok_or_else(|| bad("admit restart: missing identity"))?);
            for k in 0..2 {
                traffic[k] += w.io[k];
                if !selected {
                    wasted[k] += w.io[k];
                }
            }
        }
        require(
            e.narrow_refused == (debt.len() > 4)
                && e.wrong_pin
                && e.expired == refusal("Stale")
                && e.stale_ticket == "Stale"
                && e.blocked == "Unavailable"
                && e.recovered == recovered
                && e.repeated == 0
                && e.restored == self.x.answer(0)
                && e.selected == sha256_hex(&self.x.page(&self.state))
                && e.installed == installed,
            "admit restart: bound, cut, grants or debt",
        )?;
        Ok(
            json!({"case":case,"selected":e.selected,"turn":self.state.number,"banks":self.state.banks,
            "attempts":e.attempts.iter().map(|a|(&a.result,a.depth,a.io)).collect::<Vec<_>>(),
            "workers":installed.len(),"unused_roles":if !control && !selected_c{2}else{0},
            "preparation_io":traffic,"unused_io":wasted,"max_storage_residual":residual,
            "peak_slots":peak.len(),"peak_bytes":peak.iter().map(|s|s.bytes).sum::<u64>(),
            "recovery_slots":debt.len(),"recovered":recovered,"narrow_refused":e.narrow_refused}),
        )
    }
}

fn audit(dir: &Path, r: &trial::Report, old: &pair::Control) -> Result<(Vec<Value>, usize)> {
    inventory(dir, 3)?;
    let mut io = Monitor {
        previous: None,
        layers: r.device.layers.len(),
    };
    let mut seen = BTreeSet::new();
    let mut histories = vec![];
    for (i, h) in r.histories.iter().enumerate() {
        let origin = &old.trial.histories[i];
        require(
            h.root_sha256 == origin.root_sha256 && h.dense == origin.dense,
            "admit source: history",
        )?;
        let root = dir.join(if h.dense { "scattered" } else { "sparse" });
        inventory(&root, 3)?;
        let x = Layout::new(
            &old.overlap.histories[i],
            old.source.histories[i].source.domain,
        )?;
        require(h.arms.len() == 3, "admit schedule: arms")?;
        let mut arms = vec![];
        for (a, name) in h.arms.iter().zip(["Combined", "Split", "Pool"]) {
            require(a.cloned <= 22, "admit source: clone count")?;
            let cases: &[Case] = if name == "Combined" {
                &[Control]
            } else {
                &trial::CASES
            };
            require(
                a.policy == name && a.episodes.len() == cases.len(),
                "admit schedule: policy or cases",
            )?;
            let state = State {
                masks: [0, 0],
                banks: [0, 0],
                number: 0,
            };
            let mut replay = Replay {
                x: &x,
                state,
                current: [None; 6],
                split: name == "Split",
            };
            let mut episodes = vec![];
            for (e, &case) in a.episodes.iter().zip(cases) {
                episodes.push(replay.episode(e, case, &mut io)?);
            }
            let sweeps = x.check_sweeps(
                &a.sweeps,
                [0, 0],
                &mut io,
                [
                    "admit sweep count",
                    "admit sweep: answer or charge",
                    "admit timing: sweep",
                ],
            )?;
            x.files(
                &root.join(name.to_ascii_lowercase()),
                &replay.state,
                &mut seen,
            )?;
            arms.push(json!({"policy":name,"cloned":a.cloned,"episodes":episodes,"sweeps":sweeps}));
        }
        histories.push(json!({"dense":h.dense,"arms":arms}));
    }
    Ok((histories, seen.len()))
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
        "wrong admission trial",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "retire")?);
    require(
        dir.symlink_metadata()?.is_dir(),
        "missing retirement control",
    )?;
    let previous = pinned(&dir.join("report.json"), &r.retire_sha256, 4 << 20)?;
    let (old, prior) = retire::control(cli, dir, &previous, &r.retire_sha256, "retire-bin")?;
    let (histories, files) = audit(root, &r, &old)?;
    let out = json!({"schema":"qoredb-goals/verify-admit/v1","verified":true,"qualification":"none",
    "report_sha256":pin,"retire_sha256":r.retire_sha256,"device":r.device,"files":files,"histories":histories,
    "capacity":cost::admit::compare(&prior)?,
    "limitations":[
        "Controlled pressure, not a sustained workload. Timings for planning come only from the checked D059 queued events.",
        "One preparer, one private local owner, two volumes. Recovery requires an external cut and complete reacquisition.",
        "No independent worker, placement, power-loss or qualification evidence. Identity observations are not attestations."
    ]});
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
        println!("Verified bounded repair admission · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
