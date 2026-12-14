use crate::{
    R, model,
    physical::{Environment, Grant, Records},
};
use qoredb_goals::{
    canonical::sha256_hex,
    temporal::Fact,
    weave::{self, BAND, KEYS, PAGE},
};
use serde::Serialize;
use std::os::unix::fs::FileExt;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Request {
    shape: usize,
    branch: usize,
    cut: usize,
    lo: i64,
    hi: i64,
    pin: Grant,
}

#[derive(Clone, Copy)]
struct Cursor {
    request: Request,
    next: usize,
}

struct Page {
    transactions: Vec<Vec<Fact>>,
    matched: Vec<Fact>,
    next: Option<Cursor>,
}

#[derive(Default, Serialize)]
pub struct Checks {
    pub transactions: usize,
    pub members: usize,
    pub feed_reads: usize,
    pub pages: usize,
    pub stable_retries: usize,
    pub denied: usize,
    pub effective_matches: usize,
}

fn transaction(source: &Records, band: usize, slot: usize, meter: &mut Checks) -> R<Vec<Fact>> {
    let position = (band * BAND + slot) * KEYS * 32;
    let page = position / PAGE;
    let at = position % PAGE;
    let mut raw = [0u8; PAGE];
    source
        .feed
        .read_exact_at(&mut raw, (page * PAGE) as u64)
        .map_err(|e| e.to_string())?;
    meter.feed_reads += 1;
    if source.digests[page] != sha256_hex(&raw) {
        return Err("uncommitted replay page".into());
    }
    let mut rows = vec![];
    for (k, chunk) in raw[at..at + KEYS * 32]
        .as_chunks::<32>()
        .0
        .iter()
        .enumerate()
    {
        let f = Fact::parse(chunk)?;
        if f.slot() != slot || f.key as usize != k + 1 || f.band as usize != band {
            return Err("incomplete transaction".into());
        }
        rows.push(f);
    }
    Ok(rows)
}

fn scan(
    env: &Environment,
    q: Request,
    current: Grant,
    cursor: Option<Cursor>,
    meter: &mut Checks,
) -> R<Page> {
    if q.pin != env.pin
        || !q.pin.permits(q.branch)
        || q.shape >= env.sources.len()
        || q.cut > BAND * (model::RUNS + usize::from(q.branch != 0))
        || q.lo > q.hi
        || cursor.is_some_and(|c| c.request != q)
    {
        return Err("invalid changes context".into());
    }
    let start = cursor.map_or(1, |c| c.next);
    let next = (start + 5).min(q.cut + 1);
    let mut transactions = vec![];
    let mut matched = vec![];
    for position in start..next {
        let (run, band, slot) = weave::location(q.branch, position);
        let tx = transaction(&env.sources[q.shape][run], band, slot, meter)?;
        if tx.iter().any(|v| Some(v.version) == current.purged) {
            return Err("not retained".into());
        }
        matched.extend(
            tx.iter()
                .filter(|v| v.effective >= q.lo && v.effective < q.hi)
                .copied(),
        );
        transactions.push(tx);
    }
    if q.pin != current {
        return Err("withdrawn before release".into());
    }
    Ok(Page {
        transactions,
        matched,
        next: (next <= q.cut).then_some(Cursor { request: q, next }),
    })
}

pub fn exercise(env: &Environment) -> R<Checks> {
    let mut out = Checks::default();
    for (shape, feed) in env.feeds.iter().enumerate() {
        for branch in 0..4 {
            let cut = feed.path(0, branch).len();
            let q = Request {
                shape,
                branch,
                cut,
                pin: env.pin,
                lo: 0,
                hi: 7_000_021,
            };
            let mut cursor = None;
            let mut all = vec![];
            let mut found = vec![];
            loop {
                let page = scan(env, q, env.pin, cursor, &mut out)?;
                if page.transactions.is_empty() || page.transactions.len() > 5 {
                    return Err("unbounded feed".into());
                }
                if cursor.is_some() {
                    let retry = scan(env, q, env.pin, cursor, &mut out)?;
                    if retry.transactions != page.transactions || retry.matched != page.matched {
                        return Err("unstable replay".into());
                    }
                    out.stable_retries += 1;
                    let other = Request {
                        branch: (branch + 1) % 4,
                        ..q
                    };
                    let withdrawn = Grant { mask: 0, ..env.pin };
                    for (query, grant) in [
                        (other, env.pin),
                        (Request { lo: -1, ..q }, env.pin),
                        (Request { cut: cut - 1, ..q }, env.pin),
                        (q, withdrawn),
                    ] {
                        if scan(env, query, grant, cursor, &mut out).is_ok() {
                            return Err("invalid retry accepted".into());
                        }
                        out.denied += 1;
                    }
                }
                out.pages += 1;
                all.extend(page.transactions);
                found.extend(page.matched);
                cursor = page.next;
                if cursor.is_none() {
                    break;
                }
            }
            let mut expected = vec![];
            let mut prior = [0; KEYS];
            for (run, facts) in feed.runs.iter().enumerate() {
                for tx in facts.as_chunks::<KEYS>().0 {
                    if (run == 0 && tx[0].band == 0) || tx[0].band as usize == branch {
                        for (k, v) in tx.iter().enumerate() {
                            if v.predecessor != prior[k] {
                                return Err("disjoint replay".into());
                            }
                            prior[k] = v.version;
                        }
                        expected.push(tx.to_vec());
                    }
                }
            }
            if expected != all
                || all.len() != cut
                || expected
                    .iter()
                    .flatten()
                    .filter(|f| (q.lo..q.hi).contains(&f.effective))
                    .ne(&found)
            {
                return Err("changes differ from ordered replay".into());
            }
            out.transactions += all.len();
            out.members += all.len() * KEYS;
            out.effective_matches += found.len();
        }
    }
    Ok(out)
}
