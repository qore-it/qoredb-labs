//! A different history: balanced sides, full sectors and dense first writes.
use super::{
    WEEK,
    ledger::{Params, RECEIPT_CHECKS},
    planes::{self, Fixed, TRIANGLES, UNIT},
    pressure::Pressure,
    screen::rate,
};
use serde_json::{Value, json};

const SECTOR: u128 = 512 * UNIT;
const FRESH: u128 = RECEIPT_CHECKS * SECTOR;

#[derive(Clone, Copy, Default)]
struct Best {
    choice: Option<(u128, [u8; 3])>,
    fits: u32,
}

impl Best {
    fn offer(&mut self, price: u128, layout: [u8; 3], cap: u128) {
        self.fits += u32::from(price <= cap);
        if self.choice.is_none_or(|(old, _)| price < old) {
            self.choice = Some((price, layout));
        }
    }
    fn report(self, cap: u128) -> Value {
        let (peak, [point, k, t]) = self.choice.unwrap();
        json!({"bps":rate(peak),"margin_bps":rate(cap) as i64-rate(peak) as i64,
            "fits":self.fits,"layout":[point,planes::Code::new(k).name(),planes::Code::new(t).name()]})
    }
}

#[derive(Default)]
struct Limit(Option<(u128, u128, u128, [u8; 3])>);

impl Limit {
    fn offer(&mut self, base: [u128; 5], step: [u128; 5], cap: u128, layout: [u8; 3]) {
        let n = (0..5).map(|c| (cap - base[c]) / step[c]).min().unwrap();
        if self.0.is_none_or(|(prev, ..)| n > prev) {
            let at = |m| (0..5).map(|c| base[c] + m * step[c]).max().unwrap();
            let (a, b) = (at(n), at(n + 1));
            assert!(a <= cap && b > cap);
            self.0 = Some((n, a, b, layout));
        }
    }
    fn report(self) -> Value {
        self.0.map_or(Value::Null, |(n, a, b, [point, k, t])| {
            json!({"last_per_second":n,
            "last_bps":rate(a),"next_bps":rate(b),
            "layout":[point,planes::Code::new(k).name(),planes::Code::new(t).name()]})
        })
    }
}

// In each chosen direction give two complete parallel lines to
// each side. Only one of the four can contain both failed sites.
pub fn pairs() -> Value {
    let mut peak = 0;
    let mut checks = 0;
    for a in 0..16 {
        for b in a + 1..16 {
            let lost = [a, b];
            for i in 0..8 {
                for j in i + 1..8 {
                    if i / 4 != j / 4 {
                        continue;
                    }
                    for x in 8..16 {
                        for y in x + 1..16 {
                            if x / 4 != y / 4 {
                                continue;
                            }
                            let cost = |edge| if edge == lost { 3 } else { 1 };
                            let total = cost([i, j]) + cost([x, y]);
                            assert!(total <= if a / 4 == b / 4 { 4 } else { 2 });
                            peak = peak.max(total);
                            checks += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!((peak, checks), (4, 120 * 12 * 12));
    json!({"one_direction_pairs":checks,"worst":peak})
}

pub fn price(p: &Params, f: &Fixed, b: u128, w: u128, v: &Pressure) -> Value {
    let old = f.n.div_ceil(b);
    let new = WEEK.div_ceil(b);
    let narrow = u128::from(w == 88);
    let metadata = |n: u128, endpoints: u128| {
        // 19 B explicit locator + 32 B seal per endpoint. One bit
        // per chronological position selects correction vs membership.
        51 * endpoints + 32 * (n * w).div_ceil(512) + narrow * n.div_ceil(8)
    };
    let directory = metadata(f.n, old);
    let changes = metadata(WEEK, new);
    let sidecar = |n: u128| narrow * 544 * n.div_ceil(63);
    let mut simple = [Best::default(); 5];
    let mut paired = [Best::default(); 10];
    let mut reverse = Limit::default();
    let mut adaptive = Limit::default();
    let mut hit = Limit::default();
    let mut routes = Limit::default();
    let mut layouts = 0;
    let mut compatible = 0;
    let codes = planes::codes(true);
    for &k in &codes {
        let held = k.retained(p, 512 * old);
        let growth = k.output(512 * new);
        let map = k.retained(p, directory).map(|x| x + k.output(changes));
        let full = k
            .retained(p, sidecar(f.n))
            .map(|x| x + k.output(sidecar(WEEK)));
        let correction = k.output(512 * v.drained * narrow);
        for &t in &codes {
            let tape = t.retained(p, w * f.n);
            let extra = f.nav + growth + t.output(w * WEEK);
            let replay = std::array::from_fn(|i| (2 * t.probes[i] + narrow * k.probes[i]) * SECTOR);
            let checked = std::array::from_fn(|i| replay[i] + narrow * k.probes[i] * SECTOR);
            let retry = std::array::from_fn(|i| {
                (k.probes[i] + 1 + 2 * t.probes[i] + narrow * k.probes[i]) * SECTOR
            });
            for &(point, other) in &f.without_receipts {
                let layout = [point, k.id, t.id];
                let base: [u128; 5] = std::array::from_fn(|i| other[i] + held[i] + tape[i] + extra);
                let peak = |a: [u128; 5]| a.into_iter().max().unwrap();
                let exposed = |m| peak(std::array::from_fn(|i| base[i] + m * k.probes[i] * FRESH));
                let plain = peak(base);
                let one = exposed(1);
                for (r, price) in simple.iter_mut().zip([
                    plain,
                    plain + 2 * FRESH,
                    plain + 3 * FRESH,
                    one,
                    exposed(2),
                ]) {
                    r.offer(price, layout, f.cap);
                }
                layouts += 1;
                if k.id > TRIANGLES {
                    continue;
                }
                compatible += 1;
                let both = std::array::from_fn(|i| base[i] + (k.probes[i] + 1) * FRESH);
                let add = |cost: [u128; 5]| peak(std::array::from_fn(|i| both[i] + cost[i]));
                let hits = |q| add(std::array::from_fn(|i| q * (retry[i] + checked[i])));
                let exposed_map = k.probes.map(|v| v * SECTOR);
                let linked = peak(both);
                assert_eq!(linked, one + FRESH);
                let all = std::array::from_fn(|i| map[i] + full[i]);
                let charges = [
                    linked,
                    linked + FRESH,
                    add(exposed_map.map(|s| s * RECEIPT_CHECKS)),
                    add(map),
                    add(all),
                    hits(1801),
                    hits(18_010),
                    add(std::array::from_fn(|i| {
                        all[i] + 1801 * (retry[i] + checked[i])
                    })),
                    linked + correction,
                    linked + t.output(512 * (v.prefix / 2) * narrow),
                ];
                for (r, price) in paired.iter_mut().zip(charges) {
                    r.offer(price, layout, f.cap);
                }
                if linked <= f.cap {
                    reverse.offer(both, replay, f.cap, layout);
                    adaptive.offer(both, checked, f.cap, layout);
                    hit.offer(both, retry, f.cap, layout);
                    routes.offer(both, exposed_map, f.cap, layout);
                }
            }
        }
    }
    assert_eq!((layouts, compatible), (60_016, 42_284));
    let [free, two, three, one, twice] = simple.map(|s| s.report(f.cap));
    let [
        linked,
        direct,
        third,
        locators,
        filled,
        pct,
        ten,
        joined,
        drained,
        rewrite,
    ] = paired.map(|s| s.report(f.cap));
    json!({"width":w,"slots":b,"layouts":layouts,"paired_layouts":compatible,
        "locator_seal_and_bits_bytes":directory,"all_positions_sidecar_and_seals":sidecar(f.n),
        "free":free,"two_direct":two,"three_direct":three,"one_exposed":one,"two_exposed":twice,
        "paired":linked,"plus_direct":direct,"plus_exposed":third,"plus_directory":locators,
        "directory_full_sidecar":filled,"both_one_percent":pct,"both_ten_percent":ten,
        "directory_full_sidecar_one_percent":joined,"paired_vise_drain":drained,
        "paired_vise_tape_drain":rewrite,"reverse":reverse.report(),
        "adaptive_reverse":adaptive.report(),"retry":hit.report(),"extra_route":routes.report()})
}
