//! Cross-check the cost counters by scheduling logical requests in dependency order.

use std::collections::BTreeSet;

use super::{Cuts, HEAD, Owner, SPLIT, Work};

#[derive(Clone)]
struct Read {
    owner: Owner,
    after: Vec<usize>,
}

fn owners(from: u64, to: u64) -> Vec<Owner> {
    let mut result = vec![];
    if from < to.min(SPLIT) {
        result.push(Owner::Parent);
    }
    if from.max(SPLIT) < to {
        result.extend([Owner::Left, Owner::Right]);
    }
    result
}

fn waves(reads: &[Read]) -> Vec<BTreeSet<Owner>> {
    let mut done = BTreeSet::new();
    let mut steps = vec![];
    while done.len() < reads.len() {
        let ready: Vec<_> = reads
            .iter()
            .enumerate()
            .filter(|(i, read)| !done.contains(i) && read.after.iter().all(|id| done.contains(id)))
            .map(|(i, _)| i)
            .collect();
        assert!(!ready.is_empty(), "missing or cyclic dependency");
        steps.push(ready.iter().map(|&i| reads[i].owner).collect());
        done.extend(ready);
    }
    steps
}

fn check(plan: Vec<Owner>, work: &Work) {
    let requests: Vec<_> = plan
        .into_iter()
        .map(|owner| Read {
            owner,
            after: vec![],
        })
        .collect();
    assert_eq!(
        requests.iter().map(|r| r.owner).collect::<BTreeSet<_>>(),
        work.owners.iter().copied().collect()
    );
    let mut adaptive = requests.clone();
    let mut upfront = requests.clone();
    if !requests.is_empty() {
        for owner in owners(HEAD - 1, HEAD) {
            upfront.push(Read {
                owner,
                after: vec![],
            });
            if work.fallback_slots > 0 {
                adaptive.push(Read {
                    owner,
                    after: (0..requests.len()).collect(),
                });
            }
        }
    }
    let schedule = waves(&adaptive);
    assert_eq!(schedule.len(), work.adaptive_depth);
    assert_eq!(
        schedule.iter().map(BTreeSet::len).sum::<usize>(),
        work.adaptive_contacts
    );
    assert_eq!(waves(&upfront).len(), work.eager_depth);
}

pub(super) fn verify(cuts: Cuts, shared: &Work, control: &Work) {
    let mut boundaries = cuts.starts().to_vec();
    boundaries.push(HEAD);
    boundaries.sort_unstable();
    let intervals = boundaries.windows(2).flat_map(|w| owners(w[0], w[1]));
    let suffixes = cuts
        .starts()
        .into_iter()
        .flat_map(|start| owners(start, HEAD));
    check(intervals.collect(), shared);
    check(suffixes.collect(), control);
}

#[test]
fn address_oracle_only_saves_a_wave_for_an_uncovered_dependent_read() {
    let pointer = Read {
        owner: Owner::Parent,
        after: vec![],
    };
    let mut guesses = [0, 0];
    for destination in [Owner::Left, Owner::Right] {
        let requested = Read {
            owner: destination,
            after: vec![],
        };
        let dependent = Read {
            owner: destination,
            after: vec![0],
        };
        assert_eq!(waves(&[pointer.clone(), dependent.clone()]).len(), 2);
        assert_eq!(waves(&[pointer.clone(), requested]).len(), 1);
        let mut all = vec![pointer.clone()];
        for (index, target) in [Owner::Left, Owner::Right].into_iter().enumerate() {
            let prediction = Read {
                owner: target,
                after: vec![],
            };
            all.push(prediction.clone());
            let mut single = vec![pointer.clone(), prediction];
            if target != destination {
                single.push(dependent.clone());
            }
            guesses[index] += waves(&single).len();
        }
        assert_eq!(waves(&all).len(), 1);
    }
    assert_eq!(guesses, [3, 3]);
}
