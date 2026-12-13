//! Exhaustive loss/election experiment for one ready-manifest release wave.
#[path = "origin-recovery/model.rs"]
mod model;
#[path = "origin-recovery/scenarios.rs"]
mod scenarios;

use model::{Binding, Epoch, Evidence};
use qoredb_goals::release_space::{Frontier, search};
use serde::Serialize;
use std::error::Error;

#[derive(Default, Serialize)]
struct Sweep {
    worlds: u64,
    ballots: u64,
    chosen: u64,
    missed_nonempty: u64,
    worst_with_proof: u32,
    worst_without_proof: u32,
    first_excess: Option<Excess>,
}

#[derive(Serialize)]
struct Excess {
    first: Evidence,
    second: Evidence,
    adopted: u32,
    earlier_floor: u32,
    local_floor: u32,
}

#[derive(Default)]
struct Classes {
    unseen: u64,
    observed: u64,
    chosen: u64,
}

// All acceptors in this ballot store an identical proposal. An observer
// therefore sees either that exact value or none of it.
fn classes(f: &Frontier, first: usize, second: usize) -> Classes {
    let mut totals = Classes::default();
    for a in 0..f.release.len() {
        if a & first != 0 {
            continue;
        }
        if a & !second == 0 {
            assert!(a.count_ones() < f.quorum);
            totals.unseen += 1;
        } else {
            totals.observed += 1;
            totals.chosen += u64::from(a.count_ones() >= f.quorum);
        }
    }
    totals
}

fn sweep(e: &Epoch<'_>) -> Sweep {
    let f = e.layout;
    let covers: Vec<_> = (0..=e.witnesses())
        .filter(|&m| f.bounds(0, m).is_some())
        .collect();
    let mut out = Sweep::default();
    for &first in &covers {
        for &second in &covers {
            let counts = classes(f, first, second);
            assert!(counts.chosen > 0 && counts.unseen > 0);
            for (s, &released) in f.release.iter().enumerate() {
                // Any marks added after the first fence are confined to its missing set.
                let a = Evidence {
                    visible: s & !first,
                    missing: first,
                };
                let b = Evidence {
                    visible: s & !second,
                    missing: second,
                };
                let committed = released.min(e.binding.width);
                let start = e.choose(2, a, None).unwrap();
                let lost = e.choose(3, b, None).unwrap();
                let kept = e.choose(3, b, Some(start.ballot)).unwrap();
                for decision in [start, lost, kept] {
                    assert!(
                        decision.certified <= committed && committed <= decision.ballot.through
                    );
                    let debt = decision.ballot.through - decision.certified;
                    out.worst_with_proof = out.worst_with_proof.max(debt);
                    assert!(debt <= e.cap);
                }
                assert_eq!(kept.ballot.through, start.ballot.through);
                assert_eq!(kept.ballot.evidence, a);
                let naive = start.ballot.through - lost.certified;
                out.worst_without_proof = out.worst_without_proof.max(naive);
                if naive > e.cap && out.first_excess.is_none() {
                    out.first_excess = Some(Excess {
                        first: a,
                        second: b,
                        adopted: start.ballot.through,
                        earlier_floor: start.certified,
                        local_floor: lost.certified,
                    });
                }
                out.worlds += 1;
                out.ballots += counts.unseen + counts.observed;
                out.chosen += counts.chosen;
                out.missed_nonempty += counts.unseen - 1;
            }
        }
    }
    out
}

#[derive(Serialize)]
struct Row<'a> {
    name: &'a str,
    full: Sweep,
    degraded_width: Sweep,
    boundary: scenarios::Boundary,
}

fn epoch(layout: &Frontier, cap: u32, width: u32) -> Epoch<'_> {
    Epoch {
        layout,
        cap,
        binding: Binding {
            parent: 17,
            wave: 1,
            manifest: 42,
            width,
        },
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os().nth(1).ok_or("expected Origin plan")?;
    let data = std::fs::read(path)?;
    if data != include_bytes!("../../../../docs/research/origin-plan.json") {
        return Err("only the frozen Origin plan is supported".into());
    }
    let report = search(&data)?;
    let mut rows = Vec::new();
    for layout in &report.layouts {
        if layout.guaranteed == 0 {
            return Err("fixture requires a surviving majority".into());
        }
        let full = epoch(layout, report.recovery_positions, layout.healthy);
        let shorter = epoch(layout, report.recovery_positions, layout.guaranteed);
        rows.push(Row {
            name: &layout.name,
            full: sweep(&full),
            degraded_width: sweep(&shorter),
            boundary: scenarios::exercise(&full),
        });
    }
    println!(
        "{}",
        serde_json::json!({"schema":"qoredb-origin/recovery/v1",
        "qualification_evidence":false,"plan_sha256":report.plan_sha256,"layouts":rows})
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    run()
}
