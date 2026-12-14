//! Intersect matching workload IDs; capacity at one price never pays a different clock.
#[path = "frontier-join/matrix.rs"]
mod matrix;

use matrix::{Clock, Family, Table};
use qoredb_goals::{
    canonical::sha256_hex,
    frontier_space::{Design, Plan, Row, Terms, study},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env,
    error::Error,
    fs::{self, File},
    io::{BufWriter, Write},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Timing {
    plan_sha256: String,
    qualification_evidence: bool,
    rows: Vec<Clock>,
}

fn tables<'a>(p: &Plan, times: &'a Timing) -> Result<Vec<Table<'a>>> {
    let expected = 112 * 3 * p.modes.len() * p.bulk_ns.len();
    if times.qualification_evidence
        || times.rows.len() != expected
        || p.mix_small != [200, 1000, 1800, 400, 800, 1200, 1600]
    {
        return Err("expected the complete Mix and transfer calendar grid".into());
    }
    let mut out = vec![];
    for family in [Family::Primary, Family::Transfer] {
        for &price in &p.bulk_ns {
            for mode in &p.modes {
                out.push(Table::load(p, family, price, mode, &times.rows)?);
            }
        }
    }
    Ok(out)
}

fn resources(raw: &[u8], prices: &[u8]) -> Result<Vec<Row>> {
    let mut lines = std::str::from_utf8(prices)?.lines();
    let mut verified = vec![];
    study(raw, |row| {
        let Some(line) = lines.next() else {
            return Err(qoredb_goals::GoalError::Invalid("short ledger".into()));
        };
        let claim: Row = serde_json::from_str(line)?;
        if claim != *row {
            return Err(qoredb_goals::GoalError::Invalid(
                "changed resource row".into(),
            ));
        }
        verified.push(claim);
        Ok(())
    })?;
    if lines.next().is_some() {
        return Err("surplus resource rows".into());
    }
    Ok(verified)
}

fn span(rows: &[Row], p: &Plan) -> Value {
    let mut profiles = vec![];
    let step = 1888 * p.width * (100 - p.reserve_pct) * 10_000_000 / p.payload_bps;
    for block in rows
        .chunks(Design::all().len())
        .filter(|block| block[0].scenario.small == 0)
    {
        let s = &block[0];
        let seats = ["cold", "cached"].map(|cache| {
            let mut charges = vec![];
            for goal in 0..5 {
                let fit = |r: &Row| {
                    if cache == "cold" {
                        r.cold[goal]
                    } else {
                        r.cached[goal]
                    }
                };
                let pick = block.iter().min_by_key(|r| fit(r).min_ppm).unwrap();
                let cheapest = block
                    .iter()
                    .filter(|r| fit(r).fits())
                    .min_by_key(|r| r.card.stored);
                let fastest = block.iter().max_by_key(|r| fit(r).max_qps).unwrap();
                charges.push(json!({"best":pick.design,"min_ppm":fit(pick).min_ppm,
                    "lowest_inventory":cheapest.map(|r|r.design),"qps":fit(fastest).max_qps,
                    "max_rate_design":fit(fastest).max_qps.map(|_|fastest.design)}));
            }
            json!({"cache":cache,"conditions":charges})
        });
        profiles
            .push(json!({"where":s.scenario,"raw":s.raw_floor,"pool":s.limits.pool,"seats":seats}));
    }
    let steps: Vec<_> = p
        .hardware()
        .into_iter()
        .map(|h| {
            json!({"P":h.seal_ns,"L":h.flight_ns,
        "edge":h.edge_ns<=step,"leader":h.two_round_ns<=step})
        })
        .collect();
    json!({"step_ns":step,"hardware":steps,"resources":profiles})
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [spec, cards, clocks, output] = args.as_slice() else {
        return Err("usage: frontier-join PLAN RESOURCE_JSONL CLOCKS FRESH_JSONL".into());
    };
    let raw = fs::read(spec)?;
    let plan = Plan::parse(&raw)?;
    let ledger = fs::read(cards)?;
    let rows = resources(&raw, &ledger)?;
    let source = fs::read(clocks)?;
    let input: Timing = serde_json::from_slice(&source)?;
    if input.plan_sha256 != sha256_hex(&raw) {
        return Err("unbound timing inputs".into());
    }
    let tables = tables(&plan, &input)?;
    let designs = Design::all();
    let mut file = BufWriter::new(File::create_new(output)?);
    let mut count = 0;
    let mut clocks = vec![];
    for table in tables {
        for terms in [Terms::None, Terms::Borrow, Terms::Literal] {
            clocks.push(table.summary(terms));
        }
        for context in rows
            .chunks(designs.len())
            .filter(|x| x[0].scenario.small == 0)
        {
            let s = context[0].scenario;
            let arms = table.arm_rows(&rows, s, designs.len())?;
            for warm in [false, true] {
                for goal in 0..5 {
                    let roll = table.coupled(&plan, &arms, warm, goal);
                    serde_json::to_writer(
                        &mut file,
                        &json!({
                            "family":table.family,"mode":table.mode,"bulk_ns":table.price,"pb":s.pb,"placement":s.placement,
                            "helper":s.helper_pct,"cached":warm,"coverage":goal,"result":roll
                        }),
                    )?;
                    file.write_all(b"\n")?;
                    count += 1;
                }
            }
        }
    }
    file.flush()?;
    let joint = sha256_hex(&fs::read(output)?);
    println!(
        "{}",
        json!({"schema":"qoredb-frontier/join/v1","task":plan.task,"plan_sha256":input.plan_sha256,
        "qualification_evidence":false,"rows":count,"joint_sha256":joint,"resource_sha256":sha256_hex(&ledger),
        "clocks_sha256":sha256_hex(&source),"designs":designs,"clocks":clocks,"span":span(&rows,&plan)})
    );
    Ok(())
}
