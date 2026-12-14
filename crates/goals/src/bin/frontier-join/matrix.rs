use super::*;
use qoredb_goals::frontier_space::Scenario;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Family {
    Primary,
    Transfer,
}

#[derive(Deserialize)]
pub(super) struct Clock {
    family: Family,
    id: usize,
    small: u128,
    bulk: u128,
    private: bool,
    hot: bool,
    joint: bool,
    burst: bool,
    mode: String,
    bulk_ns: u128,
    index: Terms,
    max_ns: Option<u128>,
    probe: bool,
    greedy: Option<bool>,
    fill: Option<bool>,
}

fn id(t: Terms) -> usize {
    match t {
        Terms::None => 0,
        Terms::Borrow => 1,
        Terms::Literal => 2,
    }
}
fn bits(mask: u64) -> String {
    format!("{mask:016x}")
}

pub(super) struct Table<'a> {
    pub family: Family,
    pub price: u128,
    pub mode: String,
    lanes: [Vec<&'a Clock>; 3],
}

impl<'a> Table<'a> {
    pub fn load(
        p: &Plan,
        family: Family,
        price: u128,
        mode: &str,
        records: &'a [Clock],
    ) -> Result<Self> {
        let n = if family == Family::Primary { 48 } else { 64 };
        let mut lanes: [Vec<_>; 3] = std::array::from_fn(|_| vec![]);
        for r in records
            .iter()
            .filter(|r| r.family == family && r.bulk_ns == price && r.mode == mode)
        {
            lanes[id(r.index)].push(r);
        }
        for lane in &mut lanes {
            lane.sort_by_key(|r| r.id);
            if lane.len() != n {
                return Err("missing clock profile".into());
            }
            for (i, r) in lane.iter().enumerate() {
                let key = i * 4 + 2;
                let offset = if family == Family::Primary { 0 } else { 3 };
                if r.id != key
                    || r.small != p.mix_small[offset + i / 16]
                    || r.bulk != 10 - r.small / 200
                    || r.private != (key & 4 != 0)
                    || r.joint != (key & 8 != 0)
                    || r.hot != (key & 16 != 0)
                    || r.burst != (key & 32 != 0)
                    || r.probe != r.max_ns.is_some_and(|t| t >= p.probe_ns)
                    || r.greedy.is_some() != (mode != "Mixed")
                    || r.fill.is_some() != (mode == "Pipeline")
                    || !r.probe && (r.greedy == Some(true) || r.fill == Some(true))
                {
                    return Err("misaligned schedule, dependency or probe".into());
                }
            }
        }
        Ok(Self {
            family,
            price,
            mode: mode.into(),
            lanes,
        })
    }

    pub fn summary(&self, index: Terms) -> Value {
        let v = &self.lanes[id(index)];
        json!({"family":self.family,"mode":self.mode,"bulk_ns":self.price,"index":index,
            "cases":v.len(),"impossible":v.iter().filter(|x|x.max_ns.is_none()).count(),
            "probe":v.iter().filter(|r|r.probe).count(),
            "greedy":v[0].greedy.map(|_|v.iter().filter(|r|r.greedy==Some(true)).count()),
            "fill":v[0].fill.map(|_|v.iter().filter(|r|r.fill==Some(true)).count()),
            "maxima":v.iter().map(|r|r.max_ns).collect::<Vec<_>>()})
    }

    pub fn arm_rows<'b>(&self, rows: &'b [Row], s: Scenario, n: usize) -> Result<Vec<Arm<'b>>> {
        let prices: Vec<_> = rows
            .chunks(n)
            .filter(|r| {
                let v = r[0].scenario;
                v.placement == s.placement && v.pb == s.pb && v.helper_pct == s.helper_pct
            })
            .collect();
        let mut out = vec![];
        for i in 0..n {
            let d = prices[0][i].design;
            let lane = &self.lanes[id(d.clock())];
            let mut cells = vec![];
            for r in lane {
                let v = prices
                    .iter()
                    .find(|p| p[0].scenario.small == r.small && p[0].scenario.private == r.private)
                    .ok_or("no matching inventory")?;
                cells.push(&v[i]);
            }
            out.push(Arm {
                design: d,
                rows: cells,
            });
        }
        Ok(out)
    }

    pub fn coupled(&self, p: &Plan, arms: &[Arm<'_>], cached: bool, goal: usize) -> Value {
        let count = self.lanes[0].len();
        let mut fastest = vec![None; count];
        let mut cheapest = vec![None; count];
        let mut controls = vec![];
        let mut choices = [0u64; 4];
        let mut fixed = [0u32; 4];
        let mut selected = 0;
        for (index, arm) in arms.iter().enumerate() {
            let lane = &self.lanes[id(arm.design.clock())];
            let mut masks = [0u64; 4];
            for (i, (h, r)) in lane.iter().zip(&arm.rows).enumerate() {
                let f = if cached { r.cached[goal] } else { r.cold[goal] };
                if h.probe {
                    cheapest[i] = Some(cheapest[i].map_or(f.min_ppm, |v: u128| v.min(f.min_ppm)));
                }
                if !f.fits() {
                    continue;
                }
                fastest[i] = fastest[i].max(h.max_ns);
                let ok = [true, h.probe, h.greedy == Some(true), h.fill == Some(true)];
                for (m, accept) in masks.iter_mut().zip(ok) {
                    if accept {
                        *m |= 1u64 << i;
                    }
                }
            }
            if masks[1].count_ones() > fixed[1] {
                selected = index;
            }
            for i in 0..4 {
                choices[i] |= masks[i];
                fixed[i] = fixed[i].max(masks[i].count_ones());
            }
            controls.push(bits(masks[1]));
        }
        let hardware: Vec<_> = p
            .hardware()
            .into_iter()
            .map(|h| {
                [h.edge_ns, h.two_round_ns].map(|price| {
                    fastest
                        .iter()
                        .filter(|t| t.is_some_and(|v| v >= price))
                        .count()
                })
            })
            .collect();
        let at_probe: Vec<_> = fastest
            .iter()
            .flatten()
            .filter(|&&v| v >= p.probe_ns)
            .copied()
            .collect();
        let tightest = at_probe.iter().min().copied();
        let ceilings: Vec<_> = p
            .flight_ns
            .iter()
            .map(|&flight| {
                [
                    tightest.and_then(|v| v.checked_sub(flight)),
                    tightest
                        .and_then(|v| v.checked_sub(4 * flight + p.decision_cpu_ns))
                        .map(|n| n / 2),
                ]
            })
            .collect();
        let worst_price = cheapest
            .iter()
            .copied()
            .collect::<Option<Vec<_>>>()
            .and_then(|v| v.into_iter().max());
        json!({"fixed":fixed,"best":selected,"free":choices.map(u64::count_ones),"masks":choices.map(bits),
            "by_design":controls,"hardware":hardware,"tightest":tightest,"ceilings":ceilings,
            "worst_ppm":worst_price,"zero_step":fastest.iter().flatten().count()})
    }
}

pub(super) struct Arm<'a> {
    design: Design,
    rows: Vec<&'a Row>,
}
