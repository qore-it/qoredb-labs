//! Paired proof visits during growth and on the same immutable files after repair.
use super::*;
mod replay;

pub(in super::super) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "trace",
    "profile",
    "rounds",
    "payload-bytes",
    "order",
    "ranges",
    "budget",
    "sweeps",
];

#[derive(Serialize, Default)]
struct Group {
    arms: Vec<Arm>,
    evidence: Vec<oracle::Evidence>,
    replay: Vec<replay::Sweep>,
}

fn order(reverse: bool) -> Vec<(&'static str, bool)> {
    let mut pairs = Vec::new();
    for (i, mode) in MODES.into_iter().enumerate() {
        let first = i % 2 != 0;
        pairs.extend([(mode, first), (mode, !first)]);
    }
    if reverse {
        pairs.reverse();
    }
    pairs
}

fn label(mode: &str, shared: bool) -> String {
    format!("{mode}-{}", if shared { "shared" } else { "separate" })
}

struct Study<'a> {
    case: &'a Case<Partition>,
    history: &'a History,
    root: &'a Path,
    trace: &'a Trace,
    budget: &'a limits::Budget,
    sweeps: usize,
    page: usize,
}

impl Study<'_> {
    fn exercise(&self, order: &[(&'static str, bool)], groups: &mut [Group; 2]) -> Result<Value> {
        let case = self.case;
        let (id, package) = case.seed_prefix(WIDTH, |i| self.history.writes[i].clone())?;
        for &(mode, shared) in order {
            let name = label(mode, shared);
            let catalog = case.restore(&name, &package)?;
            let pool = fresh_work(&self.root.join(&name))?;
            let stream = Stream {
                trace: self.trace,
                shared: Some(shared),
                layout: None,
            };
            let arm = place(case, self.history, id, &catalog, &pool, mode, Some(stream))?;
            groups[usize::from(shared)].arms.push(arm);
        }
        for group in groups.iter_mut() {
            group
                .arms
                .sort_by_key(|a| MODES.iter().position(|m| *m == a.mode));
            for arm in &group.arms {
                group.evidence.push(oracle::verify(
                    self.trace,
                    id,
                    self.history,
                    arm,
                    &group.arms[0].inventory,
                    &group.arms[1].inventory,
                )?);
            }
        }
        for i in 0..MODES.len() {
            same_physical(&groups[0].arms[i], &groups[1].arms[i])?;
        }
        for &(mode, shared) in order {
            let name = label(mode, shared);
            let group = &mut groups[usize::from(shared)];
            let i = MODES
                .iter()
                .position(|&m| m == mode)
                .expect("declared policy");
            let arm = &mut group.arms[i];
            let input = charge(arm)?;
            let items = model::objects(&arm.inventory)?;
            let t = Trial {
                case,
                id,
                catalog: &case.dir.join(&name),
                pool: &self.root.join(&name),
                inv: &arm.inventory,
                items: &items,
            };
            (arm.passes, arm.repairs) =
                measure::exercise(&t, self.history, self.page, Some(shared))?;
            let checked = &group.evidence[i];
            let payload =
                arm.demand.as_ref().expect("live").held_out.count * self.trace.payload_bytes as u64;
            let mix = (
                checked.held_out_tier_bytes + checked.held_out_proof_bytes,
                payload,
            );
            (arm.prices, arm.assessment) =
                measure::price(&t, input, &arm.passes, &arm.repairs, self.budget, Some(mix))?;
        }
        // Both replays deliberately bind the very same repaired catalog and shard files.
        for &(mode, shared) in order {
            let i = MODES
                .iter()
                .position(|&m| m == mode)
                .expect("declared policy");
            let name = label(mode, false);
            let inv = &groups[0].arms[i].inventory;
            let items = model::objects(inv)?;
            let t = Trial {
                case,
                id,
                catalog: &case.dir.join(&name),
                pool: &self.root.join(&name),
                inv,
                items: &items,
            };
            let group = &groups[usize::from(shared)];
            let sweep = replay::run(self, &t, &group.arms[i], &group.evidence[i], shared)?;
            groups[usize::from(shared)].replay.push(sweep);
        }
        for group in groups.iter_mut() {
            group
                .replay
                .sort_by_key(|s| MODES.iter().position(|m| *m == s.mode));
        }
        compare_pair(groups, self.trace.payload_bytes)
    }
}

fn same_physical(a: &Arm, b: &Arm) -> Result<()> {
    let (x, y) = (&a.inventory, &b.inventory);
    let (l, r) = (
        a.demand.as_ref().expect("live"),
        b.demand.as_ref().expect("live"),
    );
    ensure(
        a.mode == b.mode
            && x.manifest_sha256 == y.manifest_sha256
            && x.frames == y.frames
            && x.objects == y.objects
            && x.sizes == y.sizes
            && x.frame_bytes == y.frame_bytes
            && a.seal.same_layout(&b.seal)
            && a.packing == b.packing
            && a.compaction == b.compaction
            && l.plan == r.plan
            && l.media == r.media
            && l.frames.frame_reads == r.frames.frame_reads
            && l.frames.frame_bytes == r.frames.frame_bytes
            && l.held_out.count == r.held_out.count,
        "sharing changed frame selection, visibility, physical reads or placement",
    )
}

fn compare_pair(groups: &[Group; 2], size: usize) -> Result<Value> {
    let [left, right] = groups;
    let per_path = |g: &Group| compare(&g.arms, &g.evidence, size);
    let separate = per_path(left)?;
    let shared = per_path(right)?;
    let mut contrasts = Vec::new();
    for (i, mode) in MODES.into_iter().enumerate() {
        let (a, b) = (&left.arms[i], &right.arms[i]);
        let (old, new) = (&left.evidence[i], &right.evidence[i]);
        let (l, r) = (
            a.demand.as_ref().expect("live"),
            b.demand.as_ref().expect("live"),
        );
        let anchors = old.held_out_frames - l.held_out.count;
        let fixed = |arm: &Arm| {
            let v = &arm.assessment;
            v["required_shared_bps"].as_u64().expect("shared")
                - v["point_bps"].as_u64().expect("points")
        };
        ensure(
            old.held_out_frames == new.held_out_frames
                && old.held_out_tier_bytes == new.held_out_tier_bytes
                && old.held_out_decoded_anchors == new.held_out_decoded_anchors
                && old.held_out_proof_bytes == new.held_out_proof_bytes + anchors * oracle::PROOF
                && old.decisions == new.decisions
                && fixed(a) == fixed(b)
                && a.assessment["required_link_bps"] == b.assessment["required_link_bps"],
            "changed frame work, demand decisions or fixed charge",
        )?;
        let (x, y) = (&left.replay[i], &right.replay[i]);
        ensure(
            x.mode == mode
                && y.mode == mode
                && x.media == y.media
                && x.points.count == y.points.count,
            "same-catalog replay changed physical read work",
        )?;
        let rates = |key: &str| [&a.assessment[key], &b.assessment[key]];
        contrasts.push(json!({"mode":mode,"points":l.held_out.count,"verified_frames":old.held_out_frames,
            "anchor_reads":anchors,"shard_bytes":old.held_out_tier_bytes,
            "proof_lookups":[old.held_out_frames,l.held_out.count],
            "proof_bytes":[old.held_out_proof_bytes,new.held_out_proof_bytes],
            "saved_verified_proof_bytes":anchors*oracle::PROOF,
            "required_shared_bps":rates("required_shared_bps"),"fits_model_only":rates("fits_model_only"),
            "required_link_bps":a.assessment["required_link_bps"],"held_out_p95_us":[l.held_out.p95_us,r.held_out.p95_us],
            "commit_p95_us":[a.commit.p95_us,b.commit.p95_us],"replay_p95_us":[x.points.p95_us,y.points.p95_us],
            "load_cpu_ticks":[l.cpu_ticks,r.cpu_ticks],"replay_cpu_ticks":[x.cpu_ticks,y.cpu_ticks]}));
    }
    Ok(json!({"separate":separate,"shared":shared,"pairs":contrasts}))
}

pub(in super::super) fn run(cli: &Cli) -> Result<ExitCode> {
    let (trace, profile, trace_sha256) = Trace::load(cli)?;
    let budget = limits::Budget::load(cli.flags.get("budget"))?;
    let page = number(cli, "ranges", 64)?;
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    let sweeps = number(cli, "sweeps", 1)?;
    let points = trace
        .rounds
        .iter()
        .flat_map(|r| r.after)
        .map(usize::from)
        .sum::<usize>();
    ensure(
        (1..=32).contains(&sweeps) && sweeps * points <= 32768,
        "expected 1..=32 sweeps and at most 32768 replay points per arm",
    )?;
    let order = match cli.flags.get("order").map(String::as_str) {
        None | Some("forward") => order(false),
        Some("reverse") => order(true),
        _ => {
            return Err(GoalError::Invalid(
                "--order must be forward or reverse".into(),
            ));
        }
    };
    let (case, root) = setup(cli, &trace)?;
    let history = trace.history(case.plan)?;
    let study = Study {
        case: &case,
        history: &history,
        root: &root,
        trace: &trace,
        budget: &budget,
        sweeps,
        page,
    };
    let mut groups = [Group::default(), Group::default()];
    let result = study.exercise(&order, &mut groups);
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-proof/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"profile":profile,"trace":trace,"trace_sha256":trace_sha256,
        "fingerprint":qoredb_goals::canonical::digest_of(&history.writes)?,"partition":case.policy,
        "ranges":page,"sweeps":sweeps,"tier_work":root,"budget":budget,
        "order":order.iter().map(|&(m,s)|label(m,s)).collect::<Vec<_>>(),
        "separate":groups[0],"shared":groups[1],"comparison":result.as_ref().ok(),
        "failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        match &result {
            Ok(rows) => {
                for r in rows["pairs"].as_array().expect("pairs") {
                    println!(
                        "{} · {} points · {} verified frames · proof visits {} → {} · {} shard B · replay p95 {} → {} µs",
                        r["mode"].as_str().unwrap_or_default(),
                        r["points"],
                        r["verified_frames"],
                        r["proof_lookups"][0],
                        r["proof_lookups"][1],
                        r["shard_bytes"],
                        r["replay_p95_us"][0],
                        r["replay_p95_us"][1]
                    );
                }
            }
            Err(e) => eprintln!("proof benchmark failure: {e}"),
        }
        println!("{status} · generated local comparison · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_orders_reverse_every_policy() {
        let mut schedule = order(false);
        assert_eq!(schedule.len(), 10);
        for m in MODES {
            for b in [false, true] {
                assert!(schedule.contains(&(m, b)));
            }
        }
        schedule.reverse();
        assert_eq!(schedule, order(true));
    }
}
