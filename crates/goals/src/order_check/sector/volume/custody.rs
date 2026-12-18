//! Reconstruct both the retired and the selected layouts; never trust a staged digest.
use super::*;
use trial::{Fault, Transfer};
use wire::{custody as trial, fence::Probe};

struct Layout {
    dense: bool,
    pack: usize,
    keys: usize,
    book: usize,
    hashes: Vec<String>,
    corrupt: String,
    answer: Probe,
    traces: Vec<access::Trace>,
}

impl Layout {
    fn new(
        dir: &Path,
        domain: [u8; 16],
        dense: bool,
        seen: &mut BTreeSet<(u64, u64)>,
    ) -> Result<Self> {
        fence::immutable(dir)?;
        let source = irregular(domain, dense)?;
        let parts = encoding::sequence(domain, 3, wire::EPOCH, &source.rows)?;
        let [pack, keys, book] = columns::check_halves(dir, &parts, seen)?.map(|b| b as usize);
        let mut hashes = vec![];
        for source_role in 0..5 {
            let group = if source_role < 2 {
                &parts[..4]
            } else {
                &parts[4..]
            };
            let bytes = group
                .iter()
                .flat_map(|p| p.packs[source_role].iter().copied())
                .collect::<Vec<_>>();
            hashes.push(sha256_hex(&bytes));
        }
        let mut damaged = parts[4..]
            .iter()
            .flat_map(|p| p.packs[4].iter().copied())
            .collect::<Vec<_>>();
        damaged[0] ^= 1;
        Ok(Self {
            dense,
            pack,
            keys,
            book,
            hashes,
            corrupt: sha256_hex(&damaged),
            answer: fence::witness(&source)?,
            traces: access::evaluate(&source, true)?,
        })
    }

    fn schedule(&self, t: &Transfer, j: usize) -> Result<usize> {
        let role = j / 2;
        let full = (j + role + usize::from(self.dense)).is_multiple_of(2);
        let (volume, initial, selected) = match role {
            0 => (0, [0u8, 0], [0u8, 0]),
            1 => (0, [2, 0], [0, 0]),
            2 => (1, [3, 12], [3, 8]),
            3 => (1, [3, 12], [3, 4]),
            4 => (1, [0, 0], [0, 0]),
            _ => return Err(bad("custody schedule: role")),
        };
        let donors = (0..5)
            .filter(|&r| r != role && initial[volume] & (1 << r) == 0)
            .take(3)
            .collect::<Vec<usize>>();
        let watches = |m: [u8; 2]| 16 - (m[0].count_ones() + m[1].count_ones()) as usize;
        require(
            t.role == role
                && t.volume == volume
                && t.full == full
                && t.adaptive == role.is_multiple_of(2)
                && t.initial == initial
                && t.selected == selected
                && t.donors.as_slice() == donors
                && t.watches == [watches(initial), watches(selected)],
            "custody schedule: target, order or coverage",
        )?;
        let old = match t.old {
            Some([dev, ino]) => {
                initial == selected && dev == t.staged[0] && ino > 0 && ino != t.staged[1]
            }
            None => initial != selected,
        };
        require(
            old && t.staged.iter().all(|v| *v > 0)
                && t.staged == t.verified
                && t.staged == t.installed
                && t.pack_sha256 == self.hashes[role],
            "custody identity: missing or substituted holder",
        )?;
        let mut bytes = [0usize; 6];
        bytes[role] = self.pack;
        if full {
            for (r, b) in bytes[..5].iter_mut().enumerate() {
                if selected[volume] & (1 << r) == 0 && !donors.contains(&r) {
                    *b = self.pack;
                }
            }
            bytes[5] = self.keys;
        }
        require(
            t.root_bytes == self.book && t.stage_bytes == self.pack && t.read_bytes == bytes,
            "custody bytes: readback or retained file charged incorrectly",
        )?;
        let stale = refusal("Stale");
        require(
            t.before == self.answer
                && t.current == self.answer
                && t.restored == self.answer
                && t.paused == stale
                && t.stale == stale
                && t.expired == stale,
            "custody grant: incorrect answer or refusal",
        )?;
        Ok(bytes.iter().sum())
    }

    fn transfer<'a>(&self, t: &'a Transfer, j: usize, io: &mut Monitor<'a>) -> Result<Value> {
        let checked = self.schedule(t, j)?;
        let steps = [
            t.isolate_ns,
            t.rename_ns,
            t.readback.elapsed_ns,
            t.install.elapsed_ns,
        ];
        require(
            steps
                .iter()
                .chain([&t.stage_ns, &t.build.elapsed_ns, &t.pause_ns, &t.restart_ns])
                .all(|x| CLOCK.contains(x))
                && steps.iter().sum::<u64>() <= t.pause_ns,
            "custody timing: pause or rebind",
        )?;
        let pack = self.pack as u64;
        let donors = io.window(&t.build, 3 * pack, 3 * pack.div_ceil(65536))?;
        let read = io.window(
            &t.readback,
            checked as u64,
            t.read_bytes.iter().map(|n| n.div_ceil(65536) as u64).sum(),
        )?;
        let install = io.window(&t.install, 0, 0)?;
        let observed = t.install.after.task_bytes - t.build.before.task_bytes;
        let extra = observed - 3 * pack - checked as u64;
        require(
            extra < self.keys.min(self.pack) as u64,
            "custody replay: unexplained key table or pack traffic",
        )?;
        require(t.sweeps.len() == 3, "custody sweep count")?;
        let mut sweeps = vec![];
        for ((s, expected), work) in t.sweeps.iter().zip(&self.traces).zip(wire::WORK) {
            require(
                s.work == work
                    && s.width == 512
                    && s.answers_sha256 == expected.digest
                    && s.charge == expected.split_bill(&[t.adaptive; 8], t.selected)
                    && s.prior_probes == expected.older
                    && s.prior_winners == expected.older
                    && s.cross_links == expected.links,
                "custody sweep: wrong route, charge or answer",
            )?;
            require(CLOCK.contains(&s.elapsed_ns), "custody timing: sweep")?;
            let calls = s.charge.data.iter().sum::<u64>() + s.charge.keys;
            let task = io.measure(&s.before, &s.after, 512 * calls, calls)?;
            sweeps.push(json!({"work":work,"charge":s.charge,"elapsed_ns":s.elapsed_ns,"task_bytes":task,
                "requested_bytes":calls*512,"answers_sha256":s.answers_sha256,"cross_links":s.cross_links,"prior_winners":s.prior_winners}));
        }
        let missing = t
            .selected
            .iter()
            .map(|m| m.count_ones() as usize)
            .sum::<usize>();
        let restart_bytes = 2 * (self.keys + self.book) + (10 - missing) * self.pack;
        Ok(
            json!({"full":t.full,"volume":t.volume,"role":t.role,"initial":t.initial,"selected":t.selected,"adaptive":t.adaptive,
            "donors":t.donors,"root_bytes":self.book,"donor_bytes":3*self.pack,"staged_bytes":self.pack,
            "verified_bytes":checked,"additional_bytes":checked-self.pack,"read_bytes":t.read_bytes,
            "build_task":donors,"readback_task":read,"install_task":install,"extra_task_bytes":extra,
            "build_ns":t.build.elapsed_ns,"stage_ns":t.stage_ns,"isolate_ns":t.isolate_ns,"rename_ns":t.rename_ns,
            "read_ns":t.readback.elapsed_ns,"install_ns":t.install.elapsed_ns,"active_ns":steps.iter().sum::<u64>(),
            "pause_ns":t.pause_ns,"restart_ns":t.restart_ns,"restart_bytes":restart_bytes,"watches":t.watches,"sweeps":sweeps}),
        )
    }

    fn incident(&self, x: &trial::Incident, f: Fault) -> Result<()> {
        use Fault::*;
        let verified = matches!(f, Swap | Alias | Overwrite | Unlink | Sibling | Interrupt);
        let digest = match f {
            BadPack | Overwrite => &self.corrupt,
            Unlink => "",
            _ => &self.hashes[4],
        };
        let status = match f {
            BadPack => "Corrupt",
            Interrupt => "Unavailable",
            _ => "Stale",
        };
        require(
            x.fault == f
                && x.readback == verified
                && x.result == status
                && x.changed_sha256 == digest
                && x.concurrent
                    == refusal(if f == Interrupt {
                        "Unavailable"
                    } else {
                        "Stale"
                    })
                && x.after == refusal(if f == Revoked { "Stale" } else { "Unavailable" })
                && x.restored == self.answer,
            "custody incident: missing refusal, altered witness or wrong phase",
        )
    }
}

fn refusal(reason: &str) -> Probe {
    Probe::Refusal(reason.into(), reason.into())
}

pub(super) struct Monitor<'a> {
    pub previous: Option<&'a data::Counters>,
    pub layers: usize,
}
impl<'a> Monitor<'a> {
    pub(super) fn measure(
        &mut self,
        before: &'a data::Counters,
        after: &'a data::Counters,
        bytes: u64,
        calls: u64,
    ) -> Result<u64> {
        if let Some(prev) = self.previous {
            counters::compare(prev, before, self.layers, 0, 0)?;
        }
        counters::compare(before, after, self.layers, bytes, calls)?;
        self.previous = Some(after);
        Ok(after.task_bytes - before.task_bytes)
    }
    fn window(&mut self, w: &'a trial::Window, bytes: u64, calls: u64) -> Result<u64> {
        self.measure(&w.before, &w.after, bytes, calls)
    }
}

fn audit(root: &Path, r: &trial::Report, prior: &fence::Control) -> Result<Value> {
    inventory(root, 3)?;
    let mut seen = BTreeSet::new();
    let mut io = Monitor {
        previous: None,
        layers: r.device.layers.len(),
    };
    let mut histories = vec![];
    for (i, h) in r.histories.iter().enumerate() {
        let old = &prior.trial.histories[i];
        require(
            h.dense == old.dense && h.root_sha256 == old.root_sha256 && h.cloned <= 22,
            "custody source",
        )?;
        require(h.transfers.len() == 10, "custody schedule: transfer count")?;
        let dir = root.join(if h.dense { "scattered" } else { "sparse" });
        let domain = prior.directory.histories[i].source.domain;
        let layout = Layout::new(&dir, domain, h.dense, &mut seen)?;
        let mut transfers = vec![];
        for (j, t) in h.transfers.iter().enumerate() {
            if j % 2 == 1
                && let Some(old) = t.old
            {
                require(
                    old == h.transfers[j - 1].installed,
                    "custody identity: broken replacement chain",
                )?;
            }
            transfers.push(layout.transfer(t, j, &mut io)?);
        }
        require(
            h.incidents.len() == trial::FAULTS.len(),
            "custody incident count",
        )?;
        for (x, f) in h.incidents.iter().zip(trial::FAULTS) {
            layout.incident(x, f)?;
        }
        histories.push(json!({"dense":h.dense,"cloned":h.cloned,"transfers":transfers,"incidents":h.incidents.len()}));
    }
    let capacity = cost::custody::compare(&prior.receipt, &prior.columns)?;
    Ok(
        json!({"schema":"qoredb-goals/verify-custody/v1","verified":true,"qualification":"none",
        "fence_sha256":r.fence_sha256,"files":seen.len(),"device":r.device,"histories":histories,"capacity":capacity,
        "limitations":[
            "Local closed histories and exclusive custody. Device/inode continuity, counters, durations and incident observations are not attested.",
            "A replacement which changes the root/key copy needs a different acquisition. No power-cut, grouped-file, distributed or growth handoff was exercised.",
            "Timed pause includes instrumentation. The sum of measured critical steps excludes probes and counter snapshots. Neither is a throughput guarantee."
        ]}),
    )
}

pub(super) fn control(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
    bin: &str,
) -> Result<(trial::Report, wire::Report, Value)> {
    let r: trial::Report = serde_json::from_slice(raw)?;
    require(
        r.schema == trial::SCHEMA
            && r.qualification == "none"
            && r.profile == order::PROFILE
            && r.histories.len() == 2,
        "wrong custody trial",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "fence")?);
    require(dir.symlink_metadata()?.is_dir(), "missing fence control")?;
    let original = pinned(&dir.join("report.json"), &r.fence_sha256, 4 << 20)?;
    let prior = fence::control(cli, dir, &original, &r.fence_sha256, "fence-bin")?;
    let mut out = audit(root, &r, &prior)?;
    out["report_sha256"] = json!(pin);
    Ok((r, prior.directory, out))
}

pub(in crate::order_check) fn run(
    cli: &Cli,
    root: &Path,
    raw: &[u8],
    pin: &str,
) -> Result<ExitCode> {
    let (_, _, out) = control(cli, root, raw, pin, "bin")?;
    if cli.json {
        print_json(&out)?;
    } else {
        println!("Verified local pack custody trial · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
