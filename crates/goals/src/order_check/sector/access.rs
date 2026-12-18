use super::*;
use data::{Bill, Probe};
use history::waves::series::Series;
use std::collections::BTreeMap;

struct Version<'a> {
    document: &'a Value,
    slot: u64,
    time: i64,
    key: u64,
    index: usize,
}

pub(super) struct Trace {
    pub probe: Probe,
    pub sha: String,
    pub answers: Vec<Option<usize>>,
    pub routes: u64,
}

pub(super) fn traces(s: &Series) -> Result<Vec<Trace>> {
    let mut slots = vec![0];
    for (row, _) in &s.rows {
        let width = row["writes"]
            .as_array()
            .ok_or_else(|| bad("sector writes"))?
            .len();
        slots.push(slots.last().copied().unwrap_or(0usize) + width);
    }
    let mut versions = vec![];
    let mut keys = BTreeMap::<u64, Vec<usize>>::new();
    for document in &s.documents {
        let key = number(document, "key")?;
        let slot = number(&document["id"], "transaction")?;
        let index = slots[slot as usize - 1] + number(&document["id"], "ordinal")? as usize;
        let time = document["time"]
            .as_i64()
            .ok_or_else(|| bad("sector time"))?;
        keys.entry(key).or_default().push(versions.len());
        versions.push(Version {
            document,
            slot,
            time,
            key,
            index,
        });
    }
    let n = versions.len();
    require(
        [2048, 4608, 6144].contains(&n),
        "sector schedule: history length",
    )?;
    let mut order = vec![];
    let mut cursor = 17;
    for _ in 0..n {
        order.push(cursor);
        cursor = (cursor + 997) % n;
    }
    require(
        order.iter().collect::<BTreeSet<_>>().len() == n,
        "incomplete point permutation",
    )?;
    let mut traces = vec![];
    for probe in data::MODES {
        let mut selected = vec![];
        let mut routes = 0;
        for (i, &index) in order.iter().enumerate() {
            let v = &versions[index];
            let answer = match probe {
                Probe::Repeat => Some(&versions[0]),
                Probe::Exact => Some(v),
                Probe::Latest | Probe::Effective => {
                    let effective = probe == Probe::Effective;
                    let at = [9, 10, 14, 19, 20][i % 5];
                    let key = if effective && i.is_multiple_of(31) {
                        255
                    } else {
                        v.key
                    };
                    if let Some(candidates) = keys.get(&key) {
                        routes += 1;
                        let mut best: Option<&Version<'_>> = None;
                        for &j in candidates {
                            let w = &versions[j];
                            if w.slot > v.slot {
                                break;
                            }
                            if !effective
                                || (w.time <= at && best.is_none_or(|prev| prev.time <= w.time))
                            {
                                best = Some(w);
                            }
                        }
                        best
                    } else {
                        None
                    }
                }
            };
            selected.push(answer);
        }
        let docs = selected
            .iter()
            .map(|v| v.map(|x| x.document))
            .collect::<Vec<_>>();
        traces.push(Trace {
            probe,
            routes,
            sha: sha256_hex(&serde_json::to_vec(&docs)?),
            answers: selected.into_iter().map(|v| v.map(|a| a.index)).collect(),
        });
    }
    Ok(traces)
}

impl Trace {
    pub fn charge(&self, k: usize, len: usize, missing: u8, width: usize) -> Bill {
        let mut b = Bill {
            routes: self.routes,
            ..Bill::default()
        };
        let mut masks = vec![vec![0u8; len / 4096]; k + 2];
        let live = |role: usize| missing & (1 << role) == 0;
        for &ordinal in self.answers.iter().flatten() {
            let role = ordinal / 8 % k;
            if live(role) {
                masks[role][ordinal / (8 * k)] |= 1 << (ordinal % 8);
                b.data[role] += 1;
            } else {
                for donor in (0..k + 2).filter(|&i| live(i)).take(k) {
                    b.data[donor] += 1;
                }
            }
        }
        for (role, tiles) in masks.iter().enumerate() {
            if !live(role) {
                b.missing_bytes += len as u64;
                continue;
            }
            for &mask in tiles {
                let cached = u64::from(mask.count_ones());
                b.cached_sectors += cached;
                let used = if width == 512 || mask == 255 { mask } else { 0 };
                b.credited_sectors += u64::from(used.count_ones());
                b.scrub_bytes += 512 * u64::from(used.count_zeros());
                // Each uncovered run starts at the boundary or after a retained slot.
                b.scrub_reads += u64::from((!used & (used << 1 | 1)).count_ones());
            }
        }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn holes_and_donor_reads_do_not_inflate_credit() {
        let t = Trace {
            probe: Probe::Exact,
            sha: String::new(),
            answers: vec![Some(0), Some(2), Some(2), Some(8), None],
            routes: 0,
        };
        let a = t.charge(2, 4096, 0, 512);
        assert_eq!(
            (a.credited_sectors, a.scrub_reads, a.scrub_bytes),
            (3, 5, 29 * 512)
        );
        let b = t.charge(2, 4096, 0, 4096);
        assert_eq!(
            (b.cached_sectors, b.credited_sectors, b.scrub_reads),
            (3, 0, 4)
        );
        let c = t.charge(2, 4096, 3, 512);
        assert_eq!(c.data, [0, 0, 4, 4, 0]);
        assert_eq!((c.credited_sectors, c.missing_bytes), (0, 8192));
    }
}
