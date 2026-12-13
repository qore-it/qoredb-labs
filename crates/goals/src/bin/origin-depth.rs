//! Exhaust all topologically indexed dependency orders and two-zone assignments.
use qoredb_goals::release_space::causal::{Depth, Zone, bound};
use serde::Serialize;

#[derive(Default, Serialize)]
struct Level {
    events: usize,
    orders: u64,
    assignments: u64,
    ideals: u64,
    tight: u64,
    counts: Vec<Vec<u64>>,
}

fn enumerate(parents: &mut [usize], i: usize, level: &mut Level) {
    if i < parents.len() {
        for deps in 0..1usize << i {
            if (0..i).all(|j| deps & (1 << j) == 0 || parents[j] & !deps == 0) {
                parents[i] = deps;
                enumerate(parents, i + 1, level);
            }
        }
        return;
    }
    level.orders += 1;
    for a in 1..(1 << parents.len()) - 1 {
        let b = bound(parents, a).unwrap();
        let mut online = Depth::default();
        let mut layers = 0;
        for (k, &mask) in parents.iter().enumerate() {
            let zone = if a & (1 << k) == 0 { Zone::B } else { Zone::A };
            let deps = (0..k).filter(|i| mask & (1 << i) != 0).collect::<Vec<_>>();
            layers = online.push(zone, &deps).unwrap();
        }
        assert_eq!(layers, b.steps as usize);
        level.assignments += 1;
        level.ideals += b.ideals as u64;
        level.counts[b.depth as usize][b.steps as usize] += 1;
        level.tight += u64::from(b.steps == b.depth);
        assert!(b.steps <= b.depth);
    }
}

fn main() {
    let levels: Vec<_> = (1..=6)
        .map(|n| {
            let mut level = Level {
                events: n,
                counts: vec![vec![0; n + 1]; n + 1],
                ..Level::default()
            };
            enumerate(&mut vec![0; n], 0, &mut level);
            level
        })
        .collect();
    let tight:Vec<_>=(1..=8).map(|layers|{
        let deps:Vec<_>=(0..2*layers).map(|i|(1usize<<(i/2*2))-1).collect();
        let zone=(0..layers).map(|i| 1<<(2*i)).sum();
        let b=bound(&deps,zone).unwrap();
        assert_eq!((b.steps,b.depth),(layers,layers));
        serde_json::json!({"parents":deps,"a":zone,"depth":layers,"path":b.path,"ideals":b.ideals})
    }).collect();
    let parallel = bound(&[0; 16], 255).unwrap();
    assert_eq!((parallel.ideals, parallel.steps), (65536, 1));
    println!(
        "{}",
        serde_json::json!({"schema":"qoredb-origin/depth/v1","qualification_evidence":false,
        "levels":levels,"tight":tight,"parallel":{"events":16,"ideals":parallel.ideals,
        "depth":parallel.depth,"path":parallel.path}})
    );
}
