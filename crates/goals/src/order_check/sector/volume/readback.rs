//! Audit work, writer exclusion and delivered service on one clock per round.
use super::*;
use cost::readback::{self as price, Sample};
use custody::Monitor;
use overlap::{Layout, State, refusal};
use wire::pair::Cut;
use wire::readback::{
    self as trial,
    ArmKind::{self, *},
    Round,
};
mod incidents;

const ROLES: [[usize; 2]; 4] = [[0, 3], [1, 2], [4, 0], [2, 4]];

struct Replay<'a> {
    x: &'a Layout,
    kind: ArmKind,
    state: State,
    ids: [[Option<[u64; 2]>; 5]; 2],
}

fn clock(c: &Cut) -> Result<()> {
    require(
        c.marks.iter().map(|p| p.0.as_str()).eq([
            "Staged",
            "Draining",
            "Locked",
            "Published",
            "Serving",
        ]) && retire::ordered(c.start_ns, &c.marks, c.end_ns)
            && c.marks[1].1 < c.held_end_ns
            && c.held_end_ns <= c.marks[2].1
            && c.marks[4].1 < c.resume_ns
            && c.resume_ns < c.end_ns,
        "readback timing: selector and response",
    )
}

fn payments(r: &Round) -> Result<u64> {
    require(
        r.payments.len() == r.cuts.len() && r.remaining == 0,
        "readback debt: outstanding",
    )?;
    let mut prior = r.free_ns;
    let mut work = 0;
    for (i, (p, c)) in r.payments.iter().zip(&r.cuts).enumerate() {
        let mut files = 0;
        let mut packs = vec![];
        let mut bytes = 0;
        for (j, w) in r.workers.iter().enumerate() {
            if c.mask & (1 << j) != 0 {
                files += if w.role < 3 { 3 } else { 1 };
                bytes += w.io[1];
                packs.push(
                    w.old
                        .ok_or_else(|| bad("readback debt: missing displaced pack"))?,
                );
            }
        }
        let t = &p.cleanup;
        let phases = ["Claimed", "Released"]
            .into_iter()
            .chain(std::iter::repeat_n("Unlinked", files))
            .chain(["Synced"]);
        require(
            p.depth == i + 1
                && p.bytes == bytes
                && p.packs == packs
                && t.removed == files
                && c.retired == files
                && p.replay == "Stale"
                && phases.eq(t.marks.iter().map(|p| p.0.as_str())),
            "readback debt: payment",
        )?;
        require(t.io == [0, 0], "readback bytes: reclamation")?;
        require(
            retire::ordered(t.start_ns, &t.marks, t.done_ns)
                && prior <= t.start_ns
                && t.done_ns <= r.total_ns,
            "readback timing: settlement",
        )?;
        prior = t.done_ns;
        work += t.done_ns - t.start_ns;
    }
    Ok(work)
}

impl Replay<'_> {
    fn cut<'a>(&mut self, c: &'a Cut, r: &Round, mask: u8, io: &mut Monitor<'a>) -> Result<u64> {
        clock(c)?;
        let mut ids = [None; 2];
        for (j, w) in r.workers.iter().enumerate() {
            let id = if mask & (1 << j) != 0 {
                self.state.banks[j] ^= 1 << w.role;
                Some(w.staged)
            } else {
                self.ids[j][w.role]
            };
            self.ids[j][w.role] = id;
            ids[j] = id;
        }
        self.state.number += 1;
        require(
            c.mask == mask
                && c.masks == [0, 0]
                && c.banks == self.state.banks
                && c.installed == ids
                && c.selected_sha256 == sha256_hex(&self.x.page(&self.state)),
            "readback cut: target, marker or installed file",
        )?;
        let answer = self.x.answer(0);
        let stale = refusal("Stale");
        require(
            c.held == answer
                && c.entry == stale
                && c.stale == stale
                && c.fresh == answer
                && c.serving == answer,
            "readback grant: delivery",
        )?;
        require(c.io == [8192, 4096], "readback bytes: selector")?;
        let residual = io.measure(&c.before, &c.after, 0, 2)?;
        require(
            residual < self.x.keys,
            "readback bytes: repeated selector read",
        )?;
        Ok(c.resume_ns - c.marks[1].1)
    }

    fn round<'a>(
        &mut self,
        r: &'a Round,
        i: usize,
        io: &mut Monitor<'a>,
        samples: &mut Vec<Sample>,
    ) -> Result<Value> {
        let forced = i == ROLES.len();
        let masks: &[u8] = if self.kind == Wave { &[3] } else { &[1, 2] };
        require(
            r.forced == forced && r.cuts.len() == masks.len(),
            "readback schedule: cuts or stall",
        )?;
        let roles = ROLES[i % ROLES.len()];
        let mut unique = BTreeSet::new();
        let mut extra = [0; 2];
        for (j, w) in r.workers.iter().enumerate() {
            require(
                w.role == roles[j] && w.volume == j,
                "readback schedule: targets",
            )?;
            extra[j] = pair::worker(self.x, w, 0, self.ids[j][w.role], io.layers)?;
            let old = w.old.ok_or_else(|| bad("pair identity: missing role"))?;
            require(
                old[0] == r.workers[0].staged[0] && unique.insert(old) && unique.insert(w.staged),
                "pair identity: alias",
            )?;
            self.ids[j][w.role] = Some(old);
        }
        let [lead, peer] = &r.workers;
        let first = &r.cuts[0];
        let last = &r.cuts[masks.len() - 1];
        pair::combined(&r.workers, io, &last.before)?;
        counters::compare(&lead.after, &first.before, io.layers, 0, 0)?;
        let mut sum = 0;
        let mut peak = 0;
        let mut busy = 0;
        for (c, &mask) in r.cuts.iter().zip(masks) {
            let interrupted = self.cut(c, r, mask, io)?;
            peak = peak.max(interrupted);
            sum += interrupted;
            busy += c.end_ns - c.start_ns;
        }
        let reading = peer.marks[2].1;
        let checked = peer.marks[3].1;
        require(
            lead.ready_ns < peer.start_ns
                && reading < first.start_ns
                && peer.ready_ns < last.start_ns
                && (self.kind == Wave || first.end_ns < last.start_ns)
                && last.end_ns <= r.free_ns
                && r.free_ns < r.total_ns
                && CLOCK.contains(&r.total_ns),
            "readback timing: preparation, trigger or release",
        )?;
        require(
            match (forced, self.kind, r.release_ns) {
                (false, _, None) => true,
                (true, Held, Some(t)) => first.marks[1].1 < t && t < checked,
                (true, Pinned, Some(t)) => first.end_ns < t && t < checked,
                _ => false,
            } && (self.kind != Held || checked < first.marks[2].1),
            "readback timing: dependency or held proof",
        )?;
        let sample = Sample {
            arm: match self.kind {
                Held => 0,
                Pinned => 1,
                Wave => 2,
            },
            dense: self.x.dense,
            first_ns: first.resume_ns - reading,
            cut_ns: sum,
            peak_ns: peak,
            selector_ns: r.free_ns - first.start_ns,
            cleanup_ns: payments(r)?,
            settle_ns: r.total_ns - first.start_ns,
            packed_ns: r.total_ns
                - (lead.ready_ns - lead.start_ns).min(first.start_ns - peer.start_ns),
            reservation_ns: r.free_ns,
        };
        let out = json!({"roles":roles,"forced":forced,"banks":self.state.banks,"worker_io":r.workers.each_ref().map(|w|w.io),
            "storage_residual":extra,"readback_ns":checked-reading,"response_before_checked":first.resume_ns<checked,
            "release_ns":r.release_ns,"first_ns":sample.first_ns,"both_ns":last.resume_ns-reading,
            "cut_ns":sum,"peak_ns":peak,"selector_calls_ns":busy,"selector_ns":sample.selector_ns,
            "trigger_delay_ns":first.start_ns-reading,"first_drain_ns":first.marks[2].1-first.marks[1].1,
            "cleanup_ns":sample.cleanup_ns,"settle_ns":sample.settle_ns,"packed_ns":sample.packed_ns,"reservation_ns":r.free_ns,"total_ns":r.total_ns,
            "marks":r.cuts.iter().map(|c|&c.selected_sha256).collect::<Vec<_>>(),
            "files":r.cuts.iter().map(|c|c.retired).sum::<usize>()});
        if !forced {
            samples.push(sample);
        }
        Ok(out)
    }
}

fn audit(dir: &Path, r: &trial::Report, old: &pair::Control, prior: &Value) -> Result<Value> {
    inventory(dir, 3)?;
    let mut samples = vec![];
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
            "readback source: history",
        )?;
        let path = dir.join(if h.dense { "scattered" } else { "sparse" });
        inventory(&path, 3)?;
        let x = Layout::new(
            &old.overlap.histories[i],
            old.source.histories[i].source.domain,
        )?;
        require(h.arms.len() == 3, "readback schedule: arm count")?;
        let order = if h.dense {
            [Wave, Pinned, Held]
        } else {
            [Held, Pinned, Wave]
        };
        let mut arms = vec![];
        for (a, kind) in h.arms.iter().zip(order) {
            require(a.cloned <= 22, "readback source: clones")?;
            require(
                a.kind == kind && a.rounds.len() == ROLES.len() + usize::from(kind != Wave),
                "readback schedule: policy or rounds",
            )?;
            let state = State {
                masks: [0, 0],
                banks: [0, 0],
                number: 0,
            };
            let mut replay = Replay {
                x: &x,
                kind,
                state,
                ids: [[None; 5]; 2],
            };
            let mut rounds = vec![];
            for (j, t) in a.rounds.iter().enumerate() {
                rounds.push(replay.round(t, j, &mut io, &mut samples)?);
            }
            let incidents = incidents::verify(a, &x, &mut replay.state)?;
            require(
                a.expired == refusal("Stale") && a.restored == x.answer(0),
                "readback grant: restart",
            )?;
            let sweeps = x.check_sweeps(
                &a.sweeps,
                [0, 0],
                &mut io,
                [
                    "readback sweep count",
                    "readback sweep: answer or charge",
                    "readback timing: sweep",
                ],
            )?;
            let label = match kind {
                Held => "held",
                Pinned => "pinned",
                Wave => "wave",
            };
            x.files(&path.join(label), &replay.state, &mut seen)?;
            arms.push(
                json!({"kind":kind,"cloned":a.cloned,"rounds":rounds,"sweeps":sweeps,
                "incidents":incidents,"last_turn":replay.state.number}),
            );
        }
        histories.push(json!({"dense":h.dense,"arms":arms}));
    }
    Ok(
        json!({"schema":"qoredb-goals/verify-readback/v1","qualification":"none","verified":true,
        "admit_sha256":r.admit_sha256,"device":r.device,"histories":histories,"files":seen.len(),
        "capacity":price::compare(prior,&samples)?,
        "limitations":[
            "One preparer reservation. The selector span includes the gap between singleton cuts; it excludes preparation before the first call.",
            "Triggered service starts after the first peer block. Forced handoffs are not service samples. Local hooks and file observations are not attestations.",
            "No independent lanes, donor isolation, distributed ownership, sustained service, power-loss or qualification evidence."
        ]}),
    )
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let r: trial::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == trial::SCHEMA
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && r.histories.len() == 2,
        "wrong readback trial",
    )?;
    counters::device(&r.device)?;
    pinned(
        Path::new(required(cli, "bin")?),
        &r.binary_sha256,
        256 << 20,
    )?;
    let dir = Path::new(required(cli, "admit")?);
    require(
        dir.symlink_metadata()?.is_dir(),
        "missing admission control",
    )?;
    let previous = pinned(&dir.join("report.json"), &r.admit_sha256, 4 << 20)?;
    let (old, prior) = admit::control(cli, dir, &previous, &r.admit_sha256, "admit-bin")?;
    let mut out = audit(root, &r, &old, &prior)?;
    out["report_sha256"] = json!(pin);
    if cli.json {
        println!("{out}");
    } else {
        println!("Verified standby readback · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
