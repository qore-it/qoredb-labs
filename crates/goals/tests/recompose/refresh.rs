use super::{
    archive::Layout,
    planes::{Fixed, UNIT, scaled},
    pressure::{self, PPM},
};
use serde_json::{Value, json};

pub struct Line {
    pub base: u128,
    pub required: u128,
    pub layout: Layout,
}

pub fn report(f: &Fixed, lines: &[Line]) -> Value {
    let pages = f.n.div_ceil(21);
    let price = |sectors: u128| {
        let refreshed = scaled(512 * sectors, 604800);
        // The floor already includes output. Require the larger of
        // the two constraints, never add packed outputs to it again.
        lines
            .iter()
            .map(|l| (l.base + l.required.max(refreshed), l.layout))
            .min_by_key(|(peak, _)| *peak)
            .unwrap()
    };
    let result = |sectors: u128| {
        let (base, layout) = price(sectors);
        let full = base + f.nav;
        json!({"sectors":sectors,"layout":layout.show(),"base_bps":base.div_ceil(UNIT),
            "with_clock_bps":full.div_ceil(UNIT),"fits":full<=f.cap,
            "margin_bps":(f.cap/UNIT) as i64-full.div_ceil(UNIT) as i64})
    };
    let threshold = |d: u128, clock: bool| {
        let nav = if clock { f.nav } else { 0 };
        let rate = |ppm| price(pressure::causal(pages, d, ppm)).0 + nav;
        if rate(0) > f.cap {
            return json!({"first_excluded_ppm":0});
        }
        if rate(PPM) <= f.cap {
            return Value::Null;
        }
        let (mut lo, mut hi) = (0, PPM);
        while hi > lo + 1 {
            let mid = (lo + hi) / 2;
            if rate(mid) > f.cap {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        assert!(rate(lo) <= f.cap && rate(hi) > f.cap);
        json!({"first_excluded_ppm":hi,"previous_bps":rate(lo).div_ceil(UNIT),
            "first_bps":rate(hi).div_ceil(UNIT)})
    };
    let rows = [1, 2].map(|d| {
        let full = pressure::causal(pages, d, PPM);
        json!({"d":d,"threshold":threshold(d,true),"no_clock_threshold":threshold(d,false),
            "half":result(pressure::causal(pages,d,PPM/2)),
            "full":result(full),"one_complete_input_pass_free":result(full.saturating_sub(pages))})
    });
    json!({"only_dense_outputs":result(0),"offline":result(pressure::offline(pages)),
        "offline_four":result(pressure::simple(pages)),"adaptive":rows})
}
