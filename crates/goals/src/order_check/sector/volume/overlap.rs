//! Reconstruct the selected banks and independently check both sides of withdrawal.
use super::*;
use cost::overlap::{self as price, Sample};
use custody::Monitor;
use wire::{
    fence::Probe,
    overlap::{self as trial, Fault, Turn, Witness},
};

mod evidence;
pub(super) use evidence::{Layout, State};

const ORDER: [(usize, usize); 7] = [(0, 1), (1, 2), (0, 0), (1, 3), (0, 4), (1, 0), (1, 0)];

fn times(t: &Turn, early: bool) -> Result<Sample> {
    let expected = if early {
        [
            "Built",
            "Staged",
            "Reading",
            "Checked",
            "Draining",
            "Locked",
            "Published",
            "Serving",
            "Collected",
        ]
    } else {
        [
            "Built",
            "Staged",
            "Draining",
            "Locked",
            "Reading",
            "Checked",
            "Published",
            "Serving",
            "Collected",
        ]
    };
    require(
        t.marks.iter().map(|(s, _)| s.as_str()).eq(expected)
            && t.marks.iter().all(|x| CLOCK.contains(&x.1))
            && t.marks.windows(2).all(|p| p[0].1 < p[1].1)
            && CLOCK.contains(&t.total_ns)
            && t.marks[8].1 <= t.total_ns,
        "overlap timing: event order",
    )?;
    let at = if early { 4 } else { 2 };
    let drain = t.marks[at].1;
    require(
        drain < t.held_end_ns
            && t.held_end_ns <= t.marks[at + 1].1
            && t.marks[7].1 < t.resume_ns
            && t.resume_ns < t.marks[8].1,
        "overlap timing: reader not drained or grant not delivered",
    )?;
    Ok(Sample {
        dense: false,
        early,
        cut_ns: t.resume_ns - drain,
        total_ns: t.total_ns,
    })
}

pub(super) fn refusal(reason: &str) -> Witness {
    Witness {
        result: Probe::Refusal(reason.into(), reason.into()),
        keys: 0,
        roles: [0; 5],
    }
}

impl Layout {
    fn traffic<'a>(&self, t: &'a Turn, early: bool, io: &mut Monitor<'a>) -> Result<u64> {
        let p = self.pack;
        let k = if t.role < 3 { self.keys } else { 0 };
        let root = if k > 0 { self.root } else { 0 };
        let rebuild = 3 * p + k;
        let verify = p + k;
        let post = if early { 0 } else { verify };
        let pre = rebuild + verify - post;
        let later_root = if early { 0 } else { root };
        let reads = [
            pre + self.root + root - later_root,
            post + later_root + 8192,
        ];
        require(
            t.pack as u64 == p
                && t.table as u64 == k
                && t.root as u64 == self.root
                && t.io_before_drain == [reads[0], verify + root + 4096]
                && t.io_after_drain == [reads[1], 0],
            "overlap bytes: phase or metadata",
        )?;
        let calls = |n: u64| n.div_ceil(65536);
        let output = calls(p) + calls(k);
        let post_calls = if early { 0 } else { output };
        let before = io.measure(
            &t.before,
            &t.drain,
            pre,
            3 * calls(p) + calls(k) + output - post_calls,
        )?;
        let after = io.measure(&t.drain, &t.after, post, post_calls)?;
        let extra = (before - pre) + (after - post);
        require(
            extra < self.keys.min(p),
            "overlap replay: unexplained storage traffic",
        )?;
        Ok(extra)
    }

    fn sweeps<'a>(&self, t: &'a Turn, io: &mut Monitor<'a>) -> Result<Vec<Value>> {
        self.check_sweeps(
            &t.sweeps,
            t.masks,
            io,
            [
                "overlap sweep count",
                "overlap sweep: answer, coverage or bill",
                "overlap timing: sweep",
            ],
        )
    }

    pub(super) fn check_sweeps<'a>(
        &self,
        sweeps: &'a [wire::columns::Sweep],
        masks: [u8; 2],
        io: &mut Monitor<'a>,
        [count, reason, timing]: [&'static str; 3],
    ) -> Result<Vec<Value>> {
        require(sweeps.len() == 3, count)?;
        let mut out = vec![];
        for ((s, x), work) in sweeps.iter().zip(&self.traces).zip(wire::WORK) {
            require(
                s.work == work
                    && s.width == 512
                    && s.answers_sha256 == x.digest
                    && s.charge == x.split_bill(&[true; 8], masks)
                    && s.prior_probes == x.older
                    && s.prior_winners == x.older
                    && s.cross_links == x.links,
                reason,
            )?;
            require(CLOCK.contains(&s.elapsed_ns), timing)?;
            let calls = s.charge.data.iter().sum::<u64>() + s.charge.keys;
            let task = io.measure(&s.before, &s.after, 512 * calls, calls)?;
            out.push(
                json!({"work":work,"charge":s.charge,"elapsed_ns":s.elapsed_ns,"task_bytes":task,
                "requested_bytes":calls*512,"answers_sha256":s.answers_sha256,
                "cross_links":s.cross_links,"prior_winners":s.prior_winners}),
            );
        }
        Ok(out)
    }

    fn incident(&self, event: &trial::Incident, expected: Fault, s: &mut State) -> Result<()> {
        use Fault::*;
        let (at, why) = match expected {
            Revoked => ("Staged", "Stale"),
            BadPack | BadKey | BadRoot => ("Staged", "Corrupt"),
            Swap | Alias => ("Checked", "Stale"),
            Permission => ("Locked", "Stale"),
            Sibling => ("Reading", "Stale"),
            Selector => ("Locked", "Corrupt"),
            Drain => ("Draining", "Unavailable"),
            Published => ("Published", "Unavailable"),
            Serving => ("Serving", "Unavailable"),
        };
        let old = match expected {
            Revoked | Sibling | Serving => refusal("Stale"),
            Published => refusal("Unavailable"),
            _ => self.answer(0),
        };
        if matches!(expected, Published | Serving) {
            s.advance(1, 0);
        }
        require(
            event.fault == expected
                && event.at == at
                && event.result == why
                && event.old == old
                && event.selected_sha256 == sha256_hex(&self.page(s))
                && event.expired == refusal("Stale")
                && event.restored == self.answer(0)
                && event.rejected_pin
                && event.blocked
                && event.cleaned == 3,
            "overlap incident: wrong witness, cut, recovery pin or debt",
        )
    }

    fn arm<'a>(
        &self,
        a: &'a trial::Arm,
        dir: &Path,
        io: &mut Monitor<'a>,
        samples: &mut Vec<Sample>,
        seen: &mut BTreeSet<(u64, u64)>,
    ) -> Result<Value> {
        require(a.turns.len() == ORDER.len(), "overlap schedule: turns")?;
        let mut current = State::initial();
        let mut installed = [[None; 5]; 2];
        let mut turns = vec![];
        for (t, (i, r)) in a.turns.iter().zip(ORDER) {
            let before = self.answer(current.masks[0]);
            let retired = current.masks[i] & (1 << r) == 0;
            let donors = (0..5)
                .filter(|&d| d != r && current.masks[i] & (1 << d) == 0)
                .take(3)
                .collect::<Vec<_>>();
            current.advance(i, r);
            require(
                t.volume == i
                    && t.role == r
                    && t.masks == current.masks
                    && t.banks == current.banks
                    && t.donors.as_slice() == donors,
                "overlap schedule: donor or selection",
            )?;
            let prior = match t.old {
                Some(id) => {
                    retired
                        && id[0] == t.installed[0]
                        && id[1] != 0
                        && id != t.installed
                        && installed[i][r].is_none_or(|expected| id == expected)
                }
                None => !retired,
            };
            require(
                prior
                    && t.installed == t.staged
                    && t.installed.iter().all(|&v| v > 0)
                    && t.selected_sha256 == sha256_hex(&self.page(&current)),
                "overlap identity: marker or replacement",
            )?;
            installed[i][r] = Some(t.installed);
            let removed = if !retired {
                0
            } else if r < 3 {
                3
            } else {
                1
            };
            require(t.retired == removed, "overlap bytes: retirement")?;
            let stale = refusal("Stale");
            require(
                t.held == before
                    && t.entry == stale
                    && t.stale == stale
                    && t.fresh == self.answer(current.masks[0])
                    && t.serving == t.fresh
                    && &t.during == if a.early { &before } else { &stale },
                "overlap grant: stale or missing witness",
            )?;
            let mut timing = times(t, a.early)?;
            timing.dense = self.dense;
            let excess = self.traffic(t, a.early, io)?;
            let sweeps = self.sweeps(t, io)?;
            turns.push(json!({"volume":i,"role":r,"masks":t.masks,"banks":t.banks,"donors":donors,"retired":removed,
                "cut_ns":timing.cut_ns,"total_ns":t.total_ns,"marks":t.marks,"held_end_ns":t.held_end_ns,
                "during":t.during,"held":t.held,"fresh":t.fresh,"serving":t.serving,"resume_ns":t.resume_ns,"selected_sha256":t.selected_sha256,
                "io_before_drain":t.io_before_drain,"io_after_drain":t.io_after_drain,
                "extra_task_bytes":excess,"sweeps":sweeps}));
            samples.push(timing);
        }
        require(CLOCK.contains(&a.restart_ns), "overlap timing: restart")?;
        require(
            a.expired == refusal("Stale") && a.restored == self.answer(0),
            "overlap grant: restart",
        )?;
        let expected = if a.early {
            trial::FAULTS.as_slice()
        } else {
            &[]
        };
        require(
            a.incidents.len() == expected.len(),
            "overlap incident count",
        )?;
        for (event, &fault) in a.incidents.iter().zip(expected) {
            self.incident(event, fault, &mut current)?;
        }
        self.files(dir, &current, seen)?;
        Ok(
            json!({"early":a.early,"cloned":a.cloned,"turns":turns,"restart_ns":a.restart_ns,
            "restart_bytes":2*(self.pack*5+self.keys+self.root)+4096,
            "incidents":a.incidents.len(),"last_turn":current.number}),
        )
    }
}

fn audit(
    root: &Path,
    r: &trial::Report,
    old: &wire::custody::Report,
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
            "overlap source",
        )?;
        let path = root.join(if h.dense { "scattered" } else { "sparse" });
        inventory(&path, 2)?;
        let layout = Layout::new(h, source.histories[i].source.domain)?;
        let mut arms = vec![];
        for (j, a) in h.arms.iter().enumerate() {
            require(a.cloned <= 12, "overlap source: clones")?;
            require(
                a.early == (h.dense == (j == 0)),
                "overlap schedule: arm order",
            )?;
            arms.push(layout.arm(
                a,
                &path.join(if a.early { "early" } else { "late" }),
                &mut io,
                &mut samples,
                &mut seen,
            )?);
        }
        histories.push(json!({"dense":h.dense,"arms":arms}));
    }
    Ok(
        json!({"schema":"qoredb-goals/verify-overlap/v1","verified":true,"qualification":"none",
        "custody_sha256":r.custody_sha256,"histories":histories,"files":seen.len(),"device":r.device,
        "capacity":price::compare(prior,&samples)?,
        "limitations":[
            "Exclusive local XFS experiment, single staging lane and one held reader. No distributed selection, power-cut or sustained rate evidence.",
            "Pins, timings, inode IDs, clone counts and thread counters are consistency checks, not attestations. Reopen requires a trusted current selection.",
            "Measured individual roles only. Parallel lanes, grouped storage, uniformly balanced losses and service deadlines are pricing assumptions."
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
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && r.histories.len() == 2,
        "wrong overlap trial",
    )?;
    counters::device(&r.device)?;
    pinned(Path::new(required(cli, bin)?), &r.binary_sha256, 256 << 20)?;
    let dir = Path::new(required(cli, "custody")?);
    require(dir.symlink_metadata()?.is_dir(), "missing custody control")?;
    let bytes = pinned(&dir.join("report.json"), &r.custody_sha256, 4 << 20)?;
    let (old, source, prior) =
        custody::control(cli, dir, &bytes, &r.custody_sha256, "custody-bin")?;
    let mut out = audit(root, &r, &old, &source, &prior)?;
    out["report_sha256"] = json!(pin);
    Ok((r, source, out))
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
        println!("Verified overlapping repair trial · {pin}");
    }
    Ok(ExitCode::SUCCESS)
}
