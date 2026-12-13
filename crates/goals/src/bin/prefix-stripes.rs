//! Invert the price of the bulk worker, holding the publication step fixed.
use qoredb_goals::{
    canonical::sha256_hex,
    envelope,
    prefix_space::{Mode, Plan},
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const SPEC: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
const FOLLOW: &[u8] = include_bytes!("../../../../docs/research/prefix-stripes.md");

fn price(p: &mut Plan, ns: u64, fees: u64) {
    for job in &mut p.calendar.lanes[1] {
        job.serial_ns = ns;
        job.held_bytes = 100160 + fees;
    }
}

fn pipeline(calendar: envelope::Plan) -> Plan {
    Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        calendar,
        mode: Mode::Pipeline,
        reply_ns: 8000,
        turn_ns: 16000,
        mixed_stride: 4,
    }
}

fn tie(calendar: envelope::Plan, path: &Path) -> Result<String> {
    let mut p = pipeline(calendar);
    let mut tests = vec![];
    for (fee, cost) in [(0, 100160), (128, 50288), (256, 25416), (512, 13172)] {
        price(&mut p, cost, fee);
        tests.push(p.fill()?);
    }
    for j in &mut p.calendar.lanes[1] {
        j.ready_ns += 1000;
    }
    tests.push(p.at_probe()?);
    tests.push(p.fill()?);
    let bytes = serde_json::to_vec(&tests)?;
    fs::write(path, &bytes)?;
    Ok(sha256_hex(&bytes))
}

fn solve(calendar: envelope::Plan, path: &Path) -> Result<String> {
    let mut p = pipeline(calendar);
    let mut lo = 0;
    let mut hi = 100161;
    let mut witness = None;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        price(&mut p, mid, 0);
        if let Some(s) = p.at_probe()? {
            lo = mid;
            witness = Some(s);
        } else {
            hi = mid;
        }
    }
    let mut arms = vec![];
    for k in [1u64, 2, 4, 8] {
        let fees = if k == 1 { 0 } else { 64 * k };
        let ns = 100000u64.div_ceil(k) + 160 + fees;
        price(&mut p, ns, fees);
        p.mode = Mode::Pipeline;
        let pipeline = p.at_probe()?;
        let greedy = p.dispatch(0)?;
        let lead = p.lead()?;
        if pipeline.is_none() && (greedy.is_some() || lead.is_some()) {
            return Err("online above exact".into());
        }
        p.mode = Mode::Turn;
        let turn = p.at_probe()?;
        p.mode = Mode::Mixed;
        let mixed = p.at_probe()?;
        arms.push((k, [pipeline, turn, mixed, greedy, lead]));
    }
    let blob = serde_json::to_vec(&(lo, witness, arms))?;
    fs::write(path, &blob)?;
    Ok(sha256_hex(&blob))
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let follow = args.first().is_some_and(|s| s == "tie");
    let [input, original, output] = &args[usize::from(follow)..] else {
        return Err("usage: prefix-stripes [tie] MIX PROOFS FRESH_DIR".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let raw = fs::read(input)?;
    if sha256_hex(&raw) != spec["mix_sha256"] {
        return Err("Mix digest mismatch".into());
    }
    let mix: Value = serde_json::from_slice(&raw)?;
    let out = Path::new(output);
    fs::create_dir(out)?;
    let mut rows = vec![];
    for (name, n) in [("primary", 192), ("fresh", 256)] {
        for id in (2..n).step_by(4) {
            let raw = fs::read(Path::new(original).join(name).join(format!("{id}.json")))?;
            let (p, _): (envelope::Plan, serde::de::IgnoredAny) = serde_json::from_slice(&raw)?;
            let prior = &mix[name]["timing"]["rows"][id];
            if sha256_hex(&serde_json::to_vec(&p)?) != prior["plan_sha256"]
                || prior["case"]["arm"] != "State"
            {
                return Err("not the original State calendar".into());
            }
            let solver = if follow { tie } else { solve };
            let sha = solver(p, &out.join(format!("{name}-{id}.json")))?;
            rows.push(json!({"family":name,"id":id,"sha256":sha}));
        }
    }
    if follow {
        let p = pipeline(envelope::Plan {
            schema: "qoredb-goals/envelope/v1".into(),
            task: serde_json::from_value(spec["task"].clone())?,
            width: 8,
            reserve_percent: 20,
            frame_ns: 82000,
            probe_ns: 32000,
            hold_bytes: 1_000_000,
            lanes: [
                vec![],
                vec![
                    envelope::Job {
                        at_ns: 0,
                        ready_ns: 0,
                        by_ns: 82000,
                        serial_ns: 160,
                        held_bytes: 100160,
                        after_other: 0,
                        hot: false
                    };
                    9
                ],
            ],
        });
        let controls = [p.dispatch(0)?, p.lead()?, p.fill()?];
        println!(
            "{}",
            json!({"schema":"qoredb-prefix/tie/v1","qualification_evidence":false,
            "tie_sha256":sha256_hex(include_bytes!("../../../../docs/research/prefix-tie.md")),
            "rows":rows,"control":[json!(p.calendar),json!(controls)]})
        );
        return Ok(());
    }
    println!(
        "{}",
        json!({"schema":"qoredb-prefix/stripes/v1","plan_sha256":sha256_hex(SPEC),
        "extension_sha256":sha256_hex(FOLLOW),"qualification_evidence":false,"rows":rows})
    );
    Ok(())
}
