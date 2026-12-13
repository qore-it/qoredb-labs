//! Price the same mixed-service calendars under different cold failure topologies.
#[path = "topology-cost/service.rs"]
mod service;

use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use service::Service;
use std::{
    env,
    error::Error,
    fs,
    io::{BufWriter, Write},
    path::Path,
};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
struct Calendar {
    id: usize,
    pb: u128,
    history_bytes: u128,
    growth: u128,
    reads_bps: u128,
    writes_bps: u128,
    audit_bps: u128,
    repair_bps: u128,
    probe: bool,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
enum Layout {
    Triple4,
    Pair4,
    Triple8,
    Scalar8,
    Array8,
    Local8,
}
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
enum Load {
    Scan,
    Uniform,
    Skew,
    Shifted,
}
const LAYOUTS: [Layout; 6] = [
    Layout::Triple4,
    Layout::Pair4,
    Layout::Triple8,
    Layout::Scalar8,
    Layout::Array8,
    Layout::Local8,
];
const LOADS: [Load; 4] = [Load::Scan, Load::Uniform, Load::Skew, Load::Shifted];

fn ceiling(mut test: impl FnMut(u64) -> bool) -> Option<u64> {
    if !test(0) {
        return None;
    }
    let mut lo = 0;
    let mut hi = 1_000_001;
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if test(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

fn fractions(bytes: &[u8], plan: &Value) -> Result<[u64; 5]> {
    let p: Value = serde_json::from_slice(bytes)?;
    if p["schema"] != "qoredb-topology/pages/v1"
        || p["plan_sha256"] != sha256_hex(SPEC)
        || p["qualification_evidence"] != false
        || p["rows"].as_array().map(Vec::len) != Some(16)
    {
        return Err("wrong page profile".into());
    }
    let mut b = [1_000_000; 5];
    for i in 0..4 {
        let r = &p["rows"][4 * i + 2];
        let count = r["packets"].as_u64().ok_or("no packet count")?;
        if r["shape"] != plan["shapes"][i]
            || r["mode"] != "Packed"
            || r["pages"] != 1024
            || !(1..=1024).contains(&count)
            || r["stored_bytes"] != count * 4160 + 16 * 1024
            || r["reads"] != 1024
        {
            return Err("bad packed measurements".into());
        }
        b[i + 1] = (count * 1_000_000).div_ceil(1024);
    }
    Ok(b)
}

fn produce(mix: &[u8], repair: &[u8], pages: &[u8], out: &Path) -> Result<Value> {
    let plan: Value = serde_json::from_slice(SPEC)?;
    if plan["mix_sha256"] != sha256_hex(mix)
        || plan["repair_sha256"] != sha256_hex(repair)
        || plan["layouts"] != json!(LAYOUTS)
        || plan["demands"] != json!(LOADS)
    {
        return Err("study inputs do not match plan".into());
    }
    let mut packet: Value = serde_json::from_slice(mix)?;
    let calendars: Vec<Calendar> = serde_json::from_value(packet["costs"].take())?;
    let bodies = fractions(pages, &plan)?;
    let mut file = BufWriter::new(fs::File::create_new(out)?);
    let mut oracle = vec![];
    let mut rows = 0;
    for p in &calendars {
        let b = ceiling(|b| p.lower(b) <= p.cap());
        oracle.push(json!({"pb":p.pb,"id":p.id,"limit":b,"raw":p.lower(1_000_000),
            "at":b.map(|v|p.lower(v)),"next":b.map_or(Some(0),|v|(v<1_000_000).then_some(v+1)).map(|v|p.lower(v))}));
        for layout in LAYOUTS {
            for demand in LOADS {
                for slow in [100, 25] {
                    let s = Service {
                        p,
                        layout,
                        slow,
                        demand,
                    };
                    let limit = ceiling(|b| s.bill(b).blockers == 0);
                    let next = match limit {
                        Some(1_000_000) => None,
                        Some(x) => Some(x + 1),
                        None => Some(0),
                    };
                    let samples = bodies.map(|b| s.bill(b));
                    let row = json!({"id":p.id,"pb":p.pb,"layout":layout,"demand":demand,"slow":slow,
                        "timing":p.probe,"limit":limit,"at":limit.map(|b|s.bill(b)),
                        "next":next.map(|b|s.bill(b)),"samples":samples});
                    serde_json::to_writer(&mut file, &row)?;
                    file.write_all(b"\n")?;
                    rows += 1;
                }
            }
        }
    }
    file.flush()?;
    file.get_ref().sync_all()?;
    Ok(
        json!({"schema":"qoredb-topology/cost/v1","plan_sha256":sha256_hex(SPEC),
        "mix_sha256":plan["mix_sha256"],"repair_sha256":plan["repair_sha256"],"qualification_evidence":false,
        "pages_sha256":sha256_hex(pages),"ledger_sha256":sha256_hex(&fs::read(out)?),
        "rows":rows,"bodies":bodies,"oracle":oracle}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [mix, repair, pages, out] = args.as_slice() else {
        return Err("usage: topology-cost MIX REPAIR PAGES NEW_LEDGER".into());
    };
    let report = produce(
        &fs::read(mix)?,
        &fs::read(repair)?,
        &fs::read(pages)?,
        Path::new(out),
    )?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inverse_domain_includes_both_endpoints_and_impossible() {
        for wanted in [None, Some(0), Some(499999), Some(1_000_000)] {
            assert_eq!(ceiling(|n| Some(n) <= wanted), wanted);
        }
    }
    #[test]
    fn balanced_reads_and_third_lane_losses_are_not_interchangeable() {
        let p = Calendar {
            id: 190,
            pb: 2,
            history_bytes: 2_633_920_000_000_000,
            growth: 131_696_000,
            reads_bps: 9_836_225_401,
            writes_bps: 5_202_295_642,
            audit_bps: 4_064_691_359,
            repair_bps: 4_355_026_456,
            probe: false,
        };
        let s = Service {
            p: &p,
            layout: Layout::Array8,
            slow: 100,
            demand: Load::Scan,
        };
        let scan = s.bill(1_000_000);
        let random = Service {
            demand: Load::Uniform,
            ..s
        }
        .bill(1_000_000);
        assert_eq!(scan.blockers, 0);
        assert_eq!(random.blockers, 64);
        assert_eq!(random.query - scan.query, 253_906_250);
        let slow = Service { slow: 25, ..s }.bill(1_000_000);
        assert!(slow.ingress > scan.ingress);
        assert_eq!(slow.link[1], 400_000_000);
        let pair = Service {
            layout: Layout::Pair4,
            ..s
        }
        .bill(1_000_000);
        assert_ne!(pair.blockers & 3, 0);
    }
}
