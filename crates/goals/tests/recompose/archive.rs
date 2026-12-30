use super::{
    DAY, WEEK,
    ledger::{Params, RECEIPT_CHECKS, SECTOR_BYTES},
    planes::{self, Code, Fixed, UNIT, scaled},
    refresh::Line,
};
use serde_json::{Value, json};

const REQUEST: u128 = SECTOR_BYTES * UNIT;
const FRESH: u128 = RECEIPT_CHECKS * REQUEST;

#[derive(Clone, Copy)]
pub struct Layout(pub u8, pub Code, pub Code);

impl Layout {
    pub fn show(self) -> Value {
        json!([self.0, self.1.name(), self.2.name()])
    }
}

#[derive(Default, Clone, Copy)]
struct Best {
    choice: Option<(u128, Layout)>,
    fits: usize,
}

impl Best {
    fn update(&mut self, layout: Layout, peak: u128, cap: u128) {
        self.fits += usize::from(peak <= cap);
        if self.choice.is_none_or(|(prior, _)| peak < prior) {
            self.choice = Some((peak, layout));
        }
    }
    fn report(self, f: &Fixed) -> Value {
        let (cost, layout) = self.choice.unwrap();
        let extra = f.cap.saturating_sub(cost);
        let unit = scaled(2, 86_400);
        let bytes = extra / unit;
        if cost <= f.cap {
            assert!(cost + bytes * unit <= f.cap && cost + (bytes + 1) * unit > f.cap);
        }
        json!({"peak_bps":cost.div_ceil(UNIT),"fits":self.fits,"layout":layout.show(),
            "margin_bps":(f.cap/UNIT) as i64-cost.div_ceil(UNIT) as i64,
            "uncoded_daily_write_and_readback_ceiling":bytes,
            "only_search_bytes_per_query":extra/(100*UNIT)})
    }
}

pub fn joined(p: &Params, f: &Fixed) -> Value {
    // The unfactored logical fields take 104 B including position.
    // Four per sector if a hit may not straddle. Also give the joined
    // layout perfect byte packing, with and without an extra read.
    let price = |width: u128, sectors: u128| {
        let mut result = Best::default();
        for i in planes::codes(true) {
            let stock = i.retained(p, width * f.n);
            for &(pm, other) in &f.without_receipts {
                let peak = (0..5)
                    .map(|c| other[c] + stock[c] + sectors * i.probes[c] * FRESH)
                    .max()
                    .unwrap()
                    + i.output(WEEK * width);
                result.update(Layout(pm, i, Code::new(0)), peak + f.nav, f.cap);
            }
        }
        let mut row = result.report(f);
        row["base_bps"] = json!((result.choice.unwrap().0 - f.nav).div_ceil(UNIT));
        row
    };
    json!({"aligned_128":price(128,1),"dense_104_one":price(104,1),
        "dense_104_two":price(104,2),"ordered_96_known_slot":price(96,1)})
}

fn peak(costs: [u128; 5]) -> u128 {
    *costs.iter().max().unwrap()
}

// Keep the old ordinal-in-tape control, the reversible pointer,
// and an unrealistically free reverse link in the same model.
pub fn split(p: &Params, f: &Fixed, width: u128) -> (Value, Vec<Line>) {
    let codes = planes::codes(true);
    let sectors = f.n.div_ceil(21);
    let keys = sectors * SECTOR_BYTES;
    let tape = f.n * width;
    let raw_seals = 32 * (sectors + tape.div_ceil(SECTOR_BYTES));
    let extra_seals = 32 * (WEEK.div_ceil(21) + (width * WEEK).div_ceil(SECTOR_BYTES));
    let mut lines = vec![];
    let mut prices = [Best::default(); 10];
    let mut layouts = 0;
    let mut reverse_limit = None;
    let mut retry_limit = None;
    let mut route_limit = None;
    let mut tape_limit = None;
    for &index in &codes {
        assert!(index.output(512) >= scaled(4 * 512, 604800));
        let stock = index.retained(p, keys);
        let padding = index.retained(p, keys - 24 * f.n);
        let output = index.output(WEEK.div_ceil(21) * SECTOR_BYTES);
        let packed = index.output(WEEK * 24);
        let seals = index
            .retained(p, raw_seals)
            .map(|v| v + index.output(extra_seals));
        let mut intercept = None;
        for &outcome in &codes {
            let saved = outcome.retained(p, tape);
            let append = outcome.output(WEEK * width);
            let six_days = outcome.output((WEEK - DAY) * width);
            let retry =
                std::array::from_fn(|c| (index.probes[c] + 2 * outcome.probes[c]) * REQUEST);
            let reverse = std::array::from_fn(|c| {
                let cross = if width == 88 { index.probes[c] } else { 0 };
                (cross + 2 * outcome.probes[c]) * REQUEST
            });
            let route = index.probes.map(|q| q * REQUEST);
            let temp = outcome.retained(p, 1);
            for &(pm, other) in &f.without_receipts {
                layouts += 1;
                let layout = Layout(pm, index, outcome);
                let paid: [u128; 5] = std::array::from_fn(|c| other[c] + stock[c] + saved[c]);
                let base = peak(paid);
                let stress = base + six_days;
                if intercept.is_none_or(|(prev, _)| stress < prev) {
                    intercept = Some((stress, layout));
                }
                let probe = std::array::from_fn(|c| paid[c] + index.probes[c] * FRESH);
                let live = probe.map(|v| v + append + output + f.nav);
                let add = |other: [u128; 5]| peak(std::array::from_fn(|c| live[c] + other[c]));
                let direct = base + append + output + f.nav + FRESH;
                let one = peak(live);
                let rates = [
                    peak(std::array::from_fn(|c| probe[c] - padding[c])) + append + packed,
                    one - f.nav,
                    direct,
                    one,
                    direct + FRESH,
                    one + FRESH,
                    add(route.map(|s| s * RECEIPT_CHECKS)),
                    add(std::array::from_fn(|c| (retry[c] + reverse[c]) * 1801)),
                    add(std::array::from_fn(|c| (retry[c] + reverse[c]) * 18_010)),
                    add(seals),
                ];
                for (best, rate) in prices.iter_mut().zip(rates) {
                    best.update(layout, rate, f.cap);
                }
                if one <= f.cap {
                    limit(&mut reverse_limit, layout, f.cap, live, reverse);
                    limit(&mut retry_limit, layout, f.cap, live, retry);
                    limit(&mut route_limit, layout, f.cap, live, route);
                    limit(&mut tape_limit, layout, f.cap, live, temp);
                }
            }
        }
        let (base, layout) = intercept.unwrap();
        lines.push(Line {
            base,
            layout,
            required: index.output((WEEK - DAY).div_ceil(21) * SECTOR_BYTES),
        });
    }
    assert_eq!(layouts, 60_016);
    let mut report = json!({"layouts":layouts,"sectors":sectors,"raw_seals":raw_seals,
        "old_tape_bytes":tape,"old_key_bytes":keys,
        "reverse_per_second":show(reverse_limit),"retry_per_second":show(retry_limit),
        "extra_exposed_probes_per_second":show(route_limit),
        "temporary_retained_bytes":show(tape_limit)});
    let names = [
        "packed_no_clock",
        "rounded_no_clock",
        "direct",
        "exposed",
        "two_direct",
        "exposed_plus_direct",
        "two_exposed",
        "both_one_percent",
        "both_ten_percent",
        "with_seal_plane",
    ];
    for (name, price) in names.into_iter().zip(prices) {
        report[name] = price.report(f);
    }
    (report, lines)
}

// Independently maximize *one* additional duty at a time. It must
// fit in every class on the same layout, not just at the winning base.
type Limit = Option<(u128, Layout, u128, u128)>;

fn limit(best: &mut Limit, layout: Layout, cap: u128, base: [u128; 5], step: [u128; 5]) {
    let n = (0..5).map(|c| (cap - base[c]) / step[c]).min().unwrap();
    if best.is_none_or(|(old, ..)| n > old) {
        let cost = |m| peak(std::array::from_fn(|c| base[c] + step[c] * m));
        let (a, b) = (cost(n), cost(n + 1));
        assert!(a <= cap && b > cap);
        *best = Some((n, layout, a, b));
    }
}

fn show(best: Limit) -> Value {
    best.map_or(Value::Null, |(n, layout, a, b)| {
        json!({
        "max":n,"layout":layout.show(),"last_bps":a.div_ceil(UNIT),"next_bps":b.div_ceil(UNIT)})
    })
}
