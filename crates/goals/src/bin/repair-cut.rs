//! Necessary pooled I/O for an arbitrary balanced placement with an empty spare.
use qoredb_goals::canonical::sha256_hex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{env, error::Error, fs};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/repair-plan.json");
const CUT: &[u8] = include_bytes!("../../../../docs/research/repair-cut.md");
const DAY: i128 = 86_400;
const WINDOW: i128 = 7 * DAY;
const SCALE: i128 = 1200;

#[derive(Deserialize)]
struct Cost {
    id: u32,
    pb: i128,
    history_bytes: i128,
    growth: i128,
    reads_bps: i128,
    writes_bps: i128,
    audit_bps: i128,
    repair_bps: i128,
    probe: bool,
}

struct Window {
    cold: i128,
    hot: i128,
    slow: i128,
    base: i128,
    growth: i128,
    credit: bool,
}

impl Window {
    fn new(p: &Cost, pct: i128, credit: bool) -> Self {
        let hot = p.growth * DAY;
        Self {
            cold: p.history_bytes - hot,
            hot,
            slow: WINDOW * p.pb * 8_000_000 * pct,
            base: p.reads_bps + p.writes_bps - p.audit_bps - 2 * p.repair_bps + p.growth,
            growth: p.growth,
            credit,
        }
    }

    // u is measured in SCALEths of a byte. Common denominator: 60 T C SCALE.
    fn price(&self, u: i128) -> i128 {
        let c = self.cold * SCALE;
        let h = self.hot * SCALE;
        let twice_read = (2 * u)
            .max(3 * (c - u))
            .max(4 * (c - u) - 2 * self.slow * SCALE);
        let steady = self.base * c + 4 * self.growth * u;
        let audit = 56 * (h + u);
        let repair = 60 * (2 * h + u) + if self.credit { 23 } else { 30 } * twice_read;
        steady * 60 * WINDOW + (audit + repair) * self.cold
    }

    fn optimum(&self) -> (i128, i128) {
        let c = self.cold * SCALE;
        let s = self.slow * SCALE;
        [c / 2, c, 3 * c / 5, (2 * c - s) / 3, c - 2 * s]
            .into_iter()
            .filter(|&u| (c / 2..=c).contains(&u))
            .map(|u| (self.price(u), u))
            .min()
            .unwrap()
    }

    // Recompute an operating point in 1/1200 history units without the envelope.
    fn grid(&self, k: i128) -> i128 {
        let need = SCALE - k;
        let third = (self.slow * 2 * SCALE).min(self.cold * need);
        let each = (self.cold * need * 2 - third).max(0);
        let cold_flow = (2 * each + third).max(2 * k * self.cold);
        let installed = self.cold * k + self.hot * SCALE;
        let mut n = 60 * WINDOW * (self.base * SCALE + 4 * k * self.growth)
            + 60 * (installed + self.hot * SCALE)
            + 30 * cold_flow
            + 4 * 14 * installed;
        if self.credit {
            n -= 7 * cold_flow;
        }
        n * self.cold
    }

    fn solve(&self, p: &Cost, pct: i128) -> Result<Value, Box<dyn Error>> {
        let (num, u) = self.optimum();
        let den = 60 * WINDOW * self.cold * SCALE;
        let (grid, nearest) = (SCALE / 2..=SCALE)
            .map(|k| (self.grid(k), k))
            .min()
            .unwrap();
        let lower = u / self.cold;
        let upper = (lower + 1).min(SCALE);
        if grid < num
            || grid
                != self
                    .price(self.cold * lower)
                    .min(self.price(self.cold * upper))
        {
            return Err("discrete search contradicts envelope".into());
        }
        Ok(
            json!({"id":p.id,"pb":p.pb,"slow_pct":pct,"credit":self.credit,
            "timing":p.probe,"cold_bytes":self.cold,"sixths":u/(SCALE/6),
            "numerator":num.to_string(),"denominator":den.to_string(),
            "grid_k":nearest,"grid_bps":(grid+den-1)/den,"min_bps":(num+den-1)/den,
            "excluded":num>den*p.pb*4_000_000_000i128}),
        )
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [mix] = args.as_slice() else {
        return Err("usage: repair-cut MIX_PACKET".into());
    };
    let plan: Value = serde_json::from_slice(PLAN)?;
    let data = fs::read(mix)?;
    if sha256_hex(&data) != plan["mix_sha256"] {
        return Err("wrong Mix packet".into());
    }
    let mut prior: Value = serde_json::from_slice(&data)?;
    let mut results = vec![];
    for p in serde_json::from_value::<Vec<Cost>>(prior["costs"].take())? {
        for pct in [100, 25, 0] {
            for credit in [false, true] {
                results.push(Window::new(&p, pct, credit).solve(&p, pct)?);
            }
        }
    }
    println!(
        "{}",
        json!({"schema":"qoredb-repair/cut/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(PLAN),"extension_sha256":sha256_hex(CUT),
        "mix_sha256":plan["mix_sha256"],"rows":results})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_third_link_changes_optimum_when_archive_writes_are_free() {
        let mut w = Window {
            hot: 0,
            cold: 3000,
            base: 0,
            slow: 0,
            growth: 0,
            credit: false,
        };
        assert_eq!(w.optimum().1, 2000 * SCALE);
        w.slow = 3000;
        assert_eq!(w.optimum().1, 1500 * SCALE);
        for k in SCALE / 2..=SCALE {
            assert_eq!(w.grid(k), w.price(k * w.cold));
        }
    }
}
