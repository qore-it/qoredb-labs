//! Whole-range relief on the actual 4/2 placement, not a new failure assumption.
use super::*;
use crate::bench_domains::oracle::check_reserve;
use crate::bench_domains::renew::pricing::arithmetic::{add, capacity, mul, rate, scale, sub};
use qoredb_goals::canonical::digest_of;

type Matrix = [[u64; 8]; 8];

struct Piece {
    slots: [usize; 4],
    bytes: u64,
}

impl Piece {
    fn edges(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.slots
            .iter()
            .enumerate()
            .flat_map(|(i, &a)| self.slots[i + 1..].iter().map(move |&b| (a, b)))
    }
}

fn matrix(items: &[Piece]) -> Matrix {
    let mut all = [[0u64; 8]; 8];
    for item in items {
        for (i, j) in item.edges() {
            all[i][j] += item.bytes;
        }
    }
    all
}

fn peak(m: &Matrix) -> u64 {
    m.iter().flatten().copied().max().expect("eight slots")
}

// For each pair the four paths partition the ranges. Do not sum across pairs.
fn floor(items: &[Piece], cap: u64) -> (usize, u64) {
    let mut bounds = (0, 0);
    for a in 0..4 {
        for b in a + 1..4 {
            let mut paths: [Vec<u64>; 4] = std::array::from_fn(|_| Vec::new());
            for p in items {
                paths[2 * (p.slots[a] % 2) + p.slots[b] % 2].push(p.bytes);
            }
            let mut count = 0;
            let mut bytes = 0;
            for mut path in paths {
                path.sort_unstable();
                let total = path.iter().sum::<u64>();
                let mut used = 0;
                let keep = path
                    .iter()
                    .take_while(|&&n| {
                        used += n;
                        used <= cap
                    })
                    .count();
                let required = path.len() - keep;
                count += required;
                bytes += total.saturating_sub(cap).max(path[..required].iter().sum());
            }
            bounds.0 = bounds.0.max(count);
            bounds.1 = bounds.1.max(bytes);
        }
    }
    bounds
}

fn admit(items: &[Piece], cap: u64, order: impl Iterator<Item = usize>) -> Vec<bool> {
    let mut used = [[0u64; 8]; 8];
    let mut reserve = vec![false; items.len()];
    for i in order {
        let p = &items[i];
        if p.edges().all(|(a, b)| used[a][b] + p.bytes <= cap) {
            for (a, b) in p.edges() {
                used[a][b] += p.bytes;
            }
        } else {
            reserve[i] = true;
        }
    }
    reserve
}

fn relieve(items: &[Piece], cap: u64) -> Result<Vec<bool>> {
    let mut loads = matrix(items);
    let mut covered = vec![false; items.len()];
    let mut order = vec![];
    while peak(&loads) > cap {
        let gain = |p: &Piece| {
            p.edges()
                .map(|(a, b)| loads[a][b].saturating_sub(cap).min(p.bytes))
                .sum::<u64>()
        };
        let index = items
            .iter()
            .enumerate()
            .filter(|(i, _)| !covered[*i])
            .max_by(|(_, l), (_, r)| {
                (u128::from(gain(l)) * u128::from(r.bytes))
                    .cmp(&(u128::from(gain(r)) * u128::from(l.bytes)))
                    .then(l.bytes.cmp(&r.bytes))
            })
            .map(|(i, _)| i)
            .ok_or_else(|| invalid("incomplete reserve"))?;
        let item = &items[index];
        for (a, b) in item.edges() {
            loads[a][b] -= item.bytes;
        }
        covered[index] = true;
        order.push(index);
    }
    for i in order.into_iter().rev() {
        let p = &items[i];
        if p.edges().all(|(a, b)| loads[a][b] + p.bytes <= cap) {
            covered[i] = false;
            for (a, b) in p.edges() {
                loads[a][b] += p.bytes;
            }
        }
    }
    Ok(covered)
}

struct Limits {
    history: u64,
    logical: u64,
    repair: u64,
    audit: u64,
    growth: u64,
    slow: u64,
    fast: u64,
    shared: u64,
    control: u64,
}

impl Limits {
    fn transfer(&self, bytes: u64) -> Result<u64> {
        rate(bytes, self.history, self.logical, self.repair)
    }

    fn evaluate(&self, items: &[Piece], chosen: &[bool], name: &str) -> Result<Value> {
        let mut reduced = matrix(items);
        let mut extra = [[0u64; 8]; 2];
        let mut selected = Vec::new();
        let mut bytes = 0;
        for (index, item) in items.iter().enumerate().filter(|(i, _)| chosen[*i]) {
            for (a, b) in item.edges() {
                reduced[a][b] -= item.bytes;
            }
            let slot = (0..2)
                .min_by_key(|&k| item.slots.iter().map(|&s| extra[k][s]).max())
                .expect("two slots");
            for &s in &item.slots {
                extra[slot][s] += item.bytes;
            }
            selected.push((index, slot));
            bytes += item.bytes;
        }
        let h = items.iter().map(|i| i.bytes).sum::<u64>();
        let original = self.transfer(peak(&matrix(items)))?;
        let slow = self.transfer(peak(&reduced))?;
        let spare = self.transfer(*extra.iter().flatten().max().expect("paths"))?;
        for g in 0..4 {
            ensure(
                extra.iter().flat_map(|r| &r[2 * g..2 * g + 2]).sum::<u64>() == bytes,
                "reserve flow did not replace one donor",
            )?;
        }
        let conversion = scale(4 * bytes, self.growth, self.logical, "assemble reserve")?;
        let audit = rate(bytes, self.history, self.logical, self.audit)?;
        let shared = add(
            &[self.control, conversion, audit],
            "shared price with reserve",
        )?;
        let links = slow <= self.slow && spare <= self.fast && original <= self.fast;
        Ok(
            json!({"policy":name,"selected_range_slot":selected,"ranges":selected.len(),
            "extra_bytes":bytes,"extra_ppm":scale(bytes,1_000_000,4*h,"reserve ratio")?,
            "slow_peak_bps":slow,"fast_peak_bps":original,"reserve_peak_bps":spare,
            "link_screen":links,"without_reserve_link_screen":original<=self.slow,
            "extra_conversion_bps":conversion,"extra_audit_bps":audit,"shared_bps":shared,
            "shared_screen":shared<=self.shared,"joint_byte_screen":links && shared<=self.shared}),
        )
    }
}

fn joint(candidate: &Value, scopes: &Value, points: &Value, cap: u64) -> Result<Value> {
    let group = scopes["classes"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["class"] == "group"))
        .ok_or_else(|| invalid("missing site loss"))?;
    ensure(
        scopes["lanes"] == 4
            && scopes["mode"] == "range"
            && points["lanes"] == 4
            && points["mode"] == "range",
        "different read and recovery subjects",
    )?;
    let extra = add(
        &[
            number(candidate, "extra_audit_bps")?,
            number(candidate, "extra_conversion_bps")?,
        ],
        "reserve costs",
    )?;
    let cold = sub(
        number(points, "degraded_cold_data_bps")?,
        number(points, "byte_bps")?,
        "cold point premium",
    )?;
    let links = candidate["link_screen"] == true;
    let mut rows = vec![];
    for r in group["grouping"]
        .as_array()
        .ok_or_else(|| invalid("missing binding prices"))?
    {
        let n = number(r, "samples_per_binding")?;
        let base = add(
            &[number(r, "with_conversion_bps")?, extra],
            "all shared costs",
        )?;
        ensure(
            n != 1 || candidate["shared_bps"] == base,
            "changed one-bind price",
        )?;
        let degraded = add(&[base, cold], "cold points during site loss")?;
        rows.push(
            json!({"samples_per_binding":n,"byte_bps":base,"cold_bps":degraded,
            "byte_fits":links&&base<=cap,"cold_fits":links&&degraded<=cap}),
        );
    }
    Ok(Value::Array(rows))
}

pub(super) fn assess(
    a: &Arm<'_>,
    price: &Value,
    prior: &Value,
    scopes: &Value,
    points: &Value,
) -> Result<Value> {
    let plan = &a.plan;
    let b = &price["budget"];
    let limits = Limits {
        history: number(b, "history_bytes")?,
        logical: number(&prior["pricing"]["evidence"]["arm"], "logical_bytes")?,
        repair: number(b, "repair_seconds")?,
        audit: number(b, "audit_seconds")?,
        growth: number(&prior["pricing"]["budget"], "growth_payload_bps")?,
        slow: number(b, "quarter_link_150_bps")?,
        fast: number(b, "usable_link_150_bps")?,
        shared: number(b, "usable_shared_150_bps")?,
        control: number(&price["container"]["group"], "with_split_bps")?,
    };
    let mut items = Vec::new();
    for (role, obj) in plan.roles.iter().zip(&plan.objects) {
        let mut slots: [usize; 4] = role
            .as_slice()
            .try_into()
            .map_err(|_| invalid("wrong group count"))?;
        slots.sort_unstable();
        ensure(
            slots.iter().enumerate().all(|(i, &s)| s / 2 == i),
            "missing reserve group",
        )?;
        items.push(Piece {
            slots,
            bytes: obj.length.div_ceil(2),
        });
    }
    let h = plan.group_bytes;
    ensure(
        (1..=255).contains(&items.len())
            && items.len() == plan.objects.len()
            && items
                .iter()
                .all(|p| (1..=9 * 1024 * 1024).contains(&p.bytes))
            && items.iter().map(|p| p.bytes).sum::<u64>() == h
            && h == number(price, "group_bytes")?,
        "reserve inventory outside trial bounds",
    )?;
    let all = matrix(&items);
    for (i, row) in all.iter().enumerate() {
        for (j, &bytes) in row.iter().enumerate().skip(i + 1) {
            ensure(
                bytes == plan.links[i][j] && bytes == plan.links[j][i],
                "lost original link",
            )?;
        }
    }
    ensure(
        limits.transfer(peak(&all))? == number(&price["group"], "link_bps")?,
        "changed peak link",
    )?;
    let cap = capacity(limits.slow, limits.history, limits.logical, limits.repair)?;
    let (count, bytes) = floor(&items, cap);
    let arrival = admit(&items, cap, 0..items.len());
    let pressure = relieve(&items, cap)?;
    let mut digests = Vec::new();
    for i in 0..items.len() {
        if arrival[i] || pressure[i] {
            let subject = a.run.subject;
            digests.push((
                i,
                check_reserve(&subject.inventory, &subject.individual, i)?,
            ));
        }
    }
    let mut candidates = Vec::new();
    for (name, chosen) in [("arrival", arrival), ("pressure", pressure)] {
        let mut v = limits.evaluate(&items, &chosen, name)?;
        v["joint"] = joint(&v, scopes, points, limits.shared)?;
        ensure(
            number(&v, "ranges")? >= count as u64
                && number(&v, "extra_bytes")? >= bytes
                && number(&v, "slow_peak_bps")? <= limits.slow,
            "invalid reserve or lower bound",
        )?;
        candidates.push(v);
    }
    Ok(
        json!({"scope":"four_lane_range_whole_group","planning_only":true,"qualification":"none",
        "independence_proven":false,"path_cap_bytes":cap,"group_bytes":h,"range_floor":count,
        "reserve_floor_bytes":bytes,"retained_bytes":mul(h,4,"four shares")?,
        "checked_ranges":digests.len(),"checked_bases":4*digests.len(),
        "reserve_sha256":digest_of(&digests)?,"candidates":candidates,
        "assumptions":[
            "One slow surviving helper; independently supplied spare with two nominal slots. Original fast helper remains.",
            "Original schedule plus reserve construction and audit. Cold replaces only point data with the worst one/two-group page bill; no read credit for parity.",
            "Whole ranges from a closed prefix. No reserve hardware, placement, metadata, CPU or recovery guarantee."
        ]}),
    )
}

#[cfg(test)]
mod tests;
