use super::*;
use qoredb_goals::{weave::Probe, weave_space::Mark};

#[derive(Default)]
pub struct Peak {
    pub work: usize,
    pub cold: usize,
    pub cut: usize,
    pub time: i64,
    pub page_cut: usize,
    pub page_time: i64,
}

impl Peak {
    fn probe(&mut self, data: &[u8], c: usize, t: i64) -> Option<usize> {
        let mut stats = Probe::default();
        let ans = stats.seek(data, c, t);
        if stats.nodes * 8 > self.work {
            self.work = stats.nodes * 8;
            self.cut = c;
            self.time = t;
        }
        if stats.pages.count_ones() as usize > self.cold {
            self.cold = stats.pages.count_ones() as usize;
            self.page_cut = c;
            self.page_time = t;
        }
        ans
    }
}

pub struct Trial {
    pub events: Vec<Mark>,
    pub restored: usize,
    pub points: usize,
    pub peak: usize,
    pub wrong: usize,
    pub witness: Option<(usize, i64, Option<usize>, Option<usize>)>,
    pub peaks: [Peak; 2],
}

fn band(winner: Option<usize>) -> Option<usize> {
    winner.map(|p| (p - 1) / BAND)
}

fn sweep(times: &[u32]) -> std::result::Result<Trial, String> {
    let events = weave::marks(times)?;
    let n = times.len();
    let mut introduced = vec![0; n + 1];
    let mut active = vec![0; n + 1];
    let mut chosen = BTreeSet::new();
    for m in &events {
        introduced[m.introduced_at] += 1;
        active[m.position] = m.introduced_at;
        if !chosen.insert((m.time, (m.position - 1) / BAND))
            || m.introduced_at < m.position
            || m.time != i64::from(times[m.position - 1])
        {
            return Err("invalid mark provenance".into());
        }
    }
    let mut sorted: Vec<_> = times
        .iter()
        .enumerate()
        .map(|(i, &t)| (i64::from(t), i + 1))
        .collect();
    sorted.sort_unstable();
    let mut required = BTreeSet::new();
    let mut cells = vec![(-1, 0, None)];
    for (i, &(t, _)) in sorted.iter().enumerate() {
        if i + 1 == n || sorted[i + 1].0 != t {
            cells.push((t, i + 1, None));
        }
    }
    let mut peaks = [Peak::default(), Peak::default()];
    let order = weave::encode("Order", times)?;
    let pruned = weave::encode("Pruned", times)?;
    let mut witness = None;
    let mut wrong = 0;
    for cut in 0..=n {
        let (mut full, mut held, mut online, mut naive) = (None, None, None, None);
        let mut index = 0;
        for (t, end, mandatory) in &mut cells {
            let before = band(full);
            let old = full;
            while index < *end {
                let p = sorted[index].1;
                index += 1;
                if p > cut {
                    continue;
                }
                full = Some(p);
                if active[p] != 0 {
                    held = Some(p);
                    if active[p] <= cut {
                        online = Some(p);
                    }
                    if active[p] == p {
                        naive = Some(p);
                    }
                }
            }
            let want = band(full);
            if full != old && (before != want || mandatory.is_some()) && *mandatory != want {
                required.insert((*t, want.unwrap()));
                *mandatory = want;
            }
            if band(held) != want
                || band(online) != want
                || peaks[0].probe(&order, cut, *t) != full
                || peaks[1].probe(&pruned, cut, *t) != held
            {
                return Err(format!("inconsistent cross-run result {cut}/{t}"));
            }
            if band(naive) != want {
                wrong += 1;
                witness.get_or_insert((cut, *t, full, naive));
            }
        }
    }
    let peak = *introduced.iter().max().unwrap();
    if required != chosen || peak > 2 {
        return Err("nonminimum projection or excessive update".into());
    }
    for (tree, bytes) in peaks.iter().zip([order.len(), pruned.len()]) {
        let h = (bytes / 8).ilog2() as usize + 1;
        if tree.work > 8 * 4 * h || tree.cold > bytes.div_ceil(PAGE) {
            return Err("excessive tree work".into());
        }
    }
    Ok(Trial {
        points: cells.len() * (n + 1),
        restored: events
            .iter()
            .filter(|m| m.position < m.introduced_at)
            .count(),
        peak,
        events,
        wrong,
        witness,
        peaks,
    })
}

pub fn measure(vectors: &[Vec<u32>]) -> Result<BTreeMap<Vec<u32>, Trial>> {
    let unique: BTreeSet<_> = vectors.iter().collect();
    let mut results = BTreeMap::new();
    for chunk in unique.into_iter().collect::<Vec<_>>().chunks(12) {
        std::thread::scope(|scope| -> Result<()> {
            let handles: Vec<_> = chunk
                .iter()
                .map(|&v| (v, scope.spawn(move || sweep(v))))
                .collect();
            for (v, handle) in handles {
                results.insert(v.clone(), handle.join().map_err(|_| "depth worker panic")??);
            }
            Ok(())
        })?;
    }
    Ok(results)
}
