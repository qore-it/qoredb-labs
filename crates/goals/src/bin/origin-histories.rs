//! Scalar oracle and directly addressable ready cuts for Origin 015.
#[path = "origin-histories/history.rs"]
mod history;
#[path = "origin-histories/oracle.rs"]
mod oracle;

use history::{Intent, Root};
use qoredb_goals::release_space::{Frontier, search};
use serde::Serialize;
use std::error::Error;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/origin-plan.json");

#[derive(Debug, Copy, Clone)]
enum Prepared<'a> {
    Roots(&'a [Root]),
    Inputs(&'a [Intent]),
    Missing,
}

fn activate(
    prepared: Prepared<'_>,
    lower: u32,
    upper: u32,
    cap: u32,
) -> Result<(&Root, u32), &'static str> {
    let tail = upper.checked_sub(lower).ok_or("reversed")?;
    match prepared {
        Prepared::Missing => Err("missing"),
        Prepared::Roots(roots) => {
            if tail > cap {
                return Err("limit");
            }
            let get = |n: u32| {
                roots
                    .get(n as usize)
                    .filter(|r| r.through == n)
                    .ok_or("missing")
            };
            get(lower)?;
            Ok((get(upper)?, tail))
        }
        Prepared::Inputs(items) => {
            if upper as usize > items.len() {
                return Err("missing");
            }
            if lower + tail > cap {
                return Err("limit");
            }
            Err("requires-replay")
        }
    }
}

#[derive(Serialize)]
struct Cases<'a> {
    name: &'a str,
    intervals: usize,
    by_debt: [usize; 2],
    input_refused: usize,
    input_replayed: usize,
    beyond_eight: usize,
    installed: [usize; 7],
}

fn exercise<'a>(f: &'a Frontier, roots: &[Root], requests: &[Intent], cap: u32) -> Cases<'a> {
    let mut out = Cases {
        name: &f.name,
        intervals: 0,
        by_debt: [0; 2],
        input_refused: 0,
        input_replayed: 0,
        beyond_eight: 0,
        installed: [0; 7],
    };
    let full = f.release.len() - 1;
    let store = Prepared::Roots(&roots[..=f.healthy as usize]);
    for lost in 0..=full {
        if f.bounds(0, lost).is_none() {
            continue;
        }
        assert!((full ^ lost).count_ones() >= f.quorum);
        for visible in 0..=full {
            let Some((lower, upper)) = f.bounds(visible, lost) else {
                continue;
            };
            let (head, charge) = activate(store, lower, upper, cap).unwrap();
            assert!(matches!(charge, 0 | 8));
            assert_eq!(head.through, upper);
            assert_eq!(
                head.retry(&requests[upper.saturating_sub(1) as usize])
                    .unwrap()
                    .map(|r| r.position),
                (upper != 0).then_some(upper)
            );
            if let Some(next) = requests.get(upper as usize) {
                assert_eq!(head.retry(next), Ok(None));
            }
            assert_eq!(
                activate(Prepared::Missing, lower, upper, cap).unwrap_err(),
                "missing"
            );
            match activate(Prepared::Inputs(requests), lower, upper, cap) {
                Err("limit") if upper > cap => out.input_refused += 1,
                Err("requires-replay") if upper <= cap => {
                    let mut replay = Root::default();
                    for intent in &requests[..upper as usize] {
                        replay.apply(intent).unwrap();
                    }
                    assert_eq!(replay.feed(0), head.feed(0));
                    out.input_replayed += 1;
                }
                _ => panic!("input-only accounting"),
            }
            out.by_debt[usize::from(charge > 0)] += 1;
            out.intervals += 1;
            out.beyond_eight += usize::from(upper > cap);
            out.installed[(upper / cap) as usize] += 1;
        }
    }
    assert_eq!(out.input_refused, out.beyond_eight);
    out
}

fn prepare(items: &[Intent]) -> Vec<Root> {
    let mut roots = vec![Root::default()];
    for r in items {
        let mut next = roots.last().unwrap().clone();
        next.apply(r).unwrap();
        roots.push(next);
    }
    roots
}

fn main() -> Result<(), Box<dyn Error>> {
    let report = search(PLAN)?;
    let path = std::env::args_os()
        .nth(1)
        .ok_or("expected release-space report")?;
    let raw = std::fs::read(path)?;
    if serde_json::to_vec_pretty(&report)? != raw.strip_suffix(b"\n").unwrap_or(&raw) {
        return Err("not the verified frozen release space".into());
    }
    let requests = history::intents();
    let roots = prepare(&requests);
    for (n, cut) in roots.iter().enumerate() {
        oracle::compare(cut, &requests[..n]);
    }
    let layouts = report
        .layouts
        .iter()
        .map(|f| exercise(f, &roots, &requests, report.recovery_positions))
        .collect::<Vec<_>>();
    let tip = roots.last().unwrap();
    let receipts = oracle::compare(tip, &requests);
    println!(
        "{}",
        serde_json::json!({"schema":"qoredb-origin/histories/v1","qualification_evidence":false,
        "plan_sha256":report.plan_sha256,"report_sha256":qoredb_goals::canonical::sha256_hex(&raw),
        "layouts":layouts,"cuts":roots.len(),"requests":requests,"receipts":receipts,
        "feed":tip.feed(0),"controls":oracle::controls(&roots,&requests),"distinctions":oracle::distinctions()})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_charges_positions_once_and_never_serves_after_refusal() {
        let requests = history::intents();
        let roots = prepare(&requests);
        let store = Prepared::Roots(&roots);
        assert_eq!(activate(store, 40, 48, 8).unwrap().1, 8);
        assert_eq!(activate(store, 39, 48, 8).unwrap_err(), "limit");
        assert_eq!(activate(store, 48, 47, 8).unwrap_err(), "reversed");
        assert_eq!(activate(store, 42, 49, 8).unwrap_err(), "missing");
        assert_eq!(
            activate(Prepared::Inputs(&requests), 0, 8, 8).unwrap_err(),
            "requires-replay"
        );
        assert_eq!(
            activate(Prepared::Inputs(&requests), 1, 9, 8).unwrap_err(),
            "limit"
        );
    }

    #[test]
    fn pending_suffix_and_conflict_receipts_are_cut_scoped() {
        let requests = history::intents();
        let roots = prepare(&requests);
        oracle::controls(&roots, &requests);
        for (i, root) in roots.iter().enumerate() {
            oracle::compare(root, &requests[..i]);
            for r in &requests[i..] {
                assert_eq!(root.retry(r), Ok(None));
            }
        }
    }
}
