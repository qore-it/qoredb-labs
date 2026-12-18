use super::*;
use std::collections::BTreeMap;
use wire::{Charge, Work};

struct Update<'a> {
    doc: &'a Value,
    slot: u64,
    time: i64,
    role: usize,
    linked: bool,
}

pub(super) struct Trace {
    pub digest: String,
    pub charge: Charge,
    pub routes: [u64; 8],
    roles: [[u64; 3]; 2],
    pub older: u64,
    pub links: u64,
}

fn query(i: usize, work: Work) -> (u64, Option<i64>) {
    if work == Work::Migration {
        return (
            [175, 176, 177, 178, 141, 225, 254][i % 7],
            Some([9, 14, 18, 28][i % 4]),
        );
    }
    let key = match i % 5 {
        4 => (103 * i) % 255,
        3 => 175 + (i / 5) % 4,
        2 => 128 + (37 * i) % 48,
        _ => (23 * i) % 48,
    };
    let time = (work == Work::Effective).then_some([7, 9, 10, 14, 19, 20, 23, 29][i % 8]);
    (key as u64, time)
}

fn segment(slot: u64) -> usize {
    (slot as usize - 1) / wire::SLOTS
}

pub(super) fn all(s: &Series) -> Result<Vec<Trace>> {
    evaluate(s, false)
}

pub(super) fn evaluate(s: &Series, split: bool) -> Result<Vec<Trace>> {
    let mut keys = BTreeMap::<u64, Vec<Update<'_>>>::new();
    let mut documents = s.documents.iter();
    for (group, rows) in s.rows.chunks(wire::SLOTS).enumerate() {
        let mut physical = 0;
        for (t, d) in rows {
            for w in t["writes"].as_array().ok_or_else(|| bad("no writes"))? {
                if d["verdict"] == "Committed" {
                    let doc = documents.next().ok_or_else(|| bad("missing delivery"))?;
                    let slot = number(&doc["id"], "transaction")?;
                    let linked = doc["previous"]["transaction"]
                        .as_u64()
                        .is_some_and(|prev| segment(prev) != group);
                    keys.entry(number(w, "key")?).or_default().push(Update {
                        doc,
                        slot,
                        linked,
                        time: doc["time"].as_i64().ok_or_else(|| bad("missing time"))?,
                        role: physical / 8 % 3,
                    });
                }
                physical += 1;
            }
        }
    }
    require(documents.next().is_none(), "unaccounted deliveries")?;
    let mut out = vec![];
    let len = s.rows.len() + 1;
    for work in wire::WORK {
        let mut answers = vec![];
        let mut charge = Charge::default();
        let mut routes = [0u64; 8];
        let mut roles = [[0; 3]; 2];
        let (mut older, mut links) = (0, 0);
        let mut cut = 17;
        let mut covered = BTreeSet::new();
        for i in 0..len {
            let (key, effective) = query(i, work);
            let docs = keys.get(&key).map_or(&[][..], Vec::as_slice);
            let best = docs
                .iter()
                .filter(|v| v.slot <= cut && effective.is_none_or(|at| v.time <= at))
                .max_by_key(|v| (effective.map_or(0, |_| v.time), v.slot));
            let upper = (cut as usize).div_ceil(wire::SLOTS);
            let lower = best
                .filter(|v| effective.is_none_or(|at| v.time == at))
                .map_or(0, |v| segment(v.slot));
            // Only the volume with the best earlier time can improve the partial volume.
            let lower = if split && upper > 4 {
                best.filter(|v| segment(v.slot) < 4)
                    .map_or(lower.max(4), |v| segment(v.slot))
            } else {
                lower
            };
            charge.requests += 1;
            charge.visits += (upper - lower) as u64;
            for (g, reads) in routes.iter_mut().enumerate().take(upper).skip(lower) {
                if docs.iter().any(|v| segment(v.slot) == g) {
                    *reads += 1;
                }
            }
            if let Some(w) = best {
                charge.hits += 1;
                charge.earlier += u64::from(segment(w.slot) < segment(cut));
                charge.linked += u64::from(w.linked);
                let owner = segment(w.slot) / 4;
                roles[owner][w.role] += 1;
                older += u64::from(owner < segment(cut) / 4);
                links += u64::from(
                    w.doc["previous"]["transaction"]
                        .as_u64()
                        .is_some_and(|slot| segment(slot) / 4 != owner),
                );
            }
            answers.push(best.map(|v| v.doc));
            covered.insert(cut);
            cut = (cut + 997) % len as u64;
        }
        require(
            covered.len() == len && charge.earlier > 0 && charge.linked > 0,
            "cut or generation coverage missing",
        )?;
        out.push(Trace {
            charge,
            roles,
            older,
            links,
            routes,
            digest: sha256_hex(&serde_json::to_vec(&answers)?),
        });
    }
    Ok(out)
}

impl Trace {
    pub fn bill(&self, patched: &[bool], missing: u8) -> Charge {
        self.split_bill(patched, [missing; 2])
    }

    pub fn split_bill(&self, patched: &[bool], masks: [u8; 2]) -> Charge {
        let mut out = Charge {
            requests: self.charge.requests,
            hits: self.charge.hits,
            earlier: self.charge.earlier,
            linked: self.charge.linked,
            visits: self.charge.visits,
            ..Charge::default()
        };
        for (g, reads) in self.routes.iter().enumerate() {
            if !patched[g] {
                out.keys += reads;
            }
        }
        for (roles, missing) in self.roles.iter().zip(masks) {
            for (role, &n) in roles.iter().enumerate() {
                if missing & (1 << role) == 0 {
                    out.data[role] += n;
                } else {
                    for i in (0..5).filter(|&i| missing & (1 << i) == 0).take(3) {
                        out.data[i] += n;
                    }
                }
            }
        }
        out
    }
}
