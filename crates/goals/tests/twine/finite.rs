//! Exhaustive tiny Twine histories with unrelated sources, repeated sources
//! and destination packs that later become sources.

use super::arena::{Arena, Key};
use super::math::eval_at;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const MAX_SEED: usize = 4;

#[derive(Default)]
struct Counters {
    histories: usize,
    batch_steps: usize,
    rule_constructions: usize,
    source_member_exclusions: usize,
    lookup_checks: usize,
    absent_checks: usize,
    max_batch: usize,
    max_rules_on_node: usize,
    max_path_hops: usize,
    max_rule_checks: usize,
    histories_repeated_source: usize,
    histories_destination_source: usize,
    histories_unrelated_sources: usize,
    batches_unrelated_sources: usize,
    nonmember_multi_matches: usize,
}

#[derive(Default)]
struct HistoryFlags {
    repeated_source: bool,
    destination_source: bool,
    unrelated_sources: bool,
}

fn universe() -> Vec<Key> {
    vec![vec![0, 0], vec![0, 1], vec![1, 0], vec![1, 1], vec![2, 0]]
}

fn absent_probes() -> Vec<Key> {
    vec![vec![9, 9], vec![10, 1]]
}

fn check_state(
    arena: &Arena,
    universe: &[Key],
    probes: &[Key],
    installed: &BTreeSet<Key>,
    counters: &mut Counters,
) {
    for key in universe {
        let lookup = arena.lookup_from(0, key);
        let expected = installed.contains(key);
        assert_eq!(lookup.found, expected, "full installed comparison");
        counters.lookup_checks += 1;
        if !expected {
            counters.absent_checks += 1;
        }
        counters.max_path_hops = counters.max_path_hops.max(lookup.path.len() - 1);
        counters.max_rule_checks = counters.max_rule_checks.max(lookup.rule_checks);
    }
    for key in probes {
        let lookup = arena.lookup_from(0, key);
        assert!(!lookup.found, "absent probe must miss");
        counters.lookup_checks += 1;
        counters.absent_checks += 1;
        counters.max_path_hops = counters.max_path_hops.max(lookup.path.len() - 1);
        counters.max_rule_checks = counters.max_rule_checks.max(lookup.rule_checks);
    }
    for node in &arena.nodes {
        counters.max_rules_on_node = counters.max_rules_on_node.max(node.rules.len());
        for member in &node.members {
            for rule in &node.rules {
                assert!(
                    eval_at(member, rule.coordinate) != rule.value,
                    "no member matches its node's outgoing rule"
                );
            }
        }
        for key in universe.iter().chain(probes.iter()) {
            if node.members.iter().any(|member| member == key) {
                continue;
            }
            let matches = node
                .rules
                .iter()
                .filter(|rule| eval_at(key, rule.coordinate) == rule.value)
                .count();
            if matches >= 2 {
                counters.nonmember_multi_matches += 1;
            }
        }
    }
}

fn run_history(
    initial: &[Key],
    batches: &[Vec<Key>],
    universe: &[Key],
    probes: &[Key],
    counters: &mut Counters,
) {
    let mut arena = Arena::new_base(initial.to_vec());
    let mut installed: BTreeSet<Key> = initial.iter().cloned().collect();
    let mut flags = HistoryFlags::default();
    let mut source_uses = vec![0usize; 1];
    check_state(&arena, universe, probes, &installed, counters);
    for batch in batches {
        let report = arena.admit_batch(0, batch);
        counters.batch_steps += 1;
        counters.rule_constructions += batch.len();
        counters.max_batch = counters.max_batch.max(batch.len());
        if source_uses.len() < arena.nodes.len() {
            source_uses.resize(arena.nodes.len(), 0);
        }
        let mut batch_sources = BTreeSet::new();
        for &source in &report.sources {
            source_uses[source] += 1;
            if source_uses[source] > 1 {
                flags.repeated_source = true;
            }
            if source != 0 {
                flags.destination_source = true;
            }
            batch_sources.insert(source);
        }
        if report.sources.len() > batch_sources.len() {
            flags.repeated_source = true;
        }
        if batch_sources.len() >= 2 {
            flags.unrelated_sources = true;
            counters.batches_unrelated_sources += 1;
        }
        for &source in batch_sources.iter() {
            let node = &arena.nodes[source];
            for rule in node
                .rules
                .iter()
                .filter(|rule| rule.target == report.target)
            {
                for member in &node.members {
                    assert!(eval_at(member, rule.coordinate) != rule.value);
                    counters.source_member_exclusions += 1;
                }
            }
        }
        for key in batch {
            assert!(installed.insert(key.clone()));
        }
        check_state(&arena, universe, probes, &installed, counters);
    }
    counters.histories += 1;
    if flags.repeated_source {
        counters.histories_repeated_source += 1;
    }
    if flags.destination_source {
        counters.histories_destination_source += 1;
    }
    if flags.unrelated_sources {
        counters.histories_unrelated_sources += 1;
    }
}

// Each ordered batching has exactly one permutation and one subset
// of the gaps between its keys. Base order doesn't affect routing.
fn permutations(
    initial: &[Key],
    order: &mut [Key],
    at: usize,
    universe: &[Key],
    probes: &[Key],
    counters: &mut Counters,
) {
    if at == order.len() {
        for mask in 0..1usize << (at - 1) {
            let mut start = 0;
            let mut batches = vec![];
            for i in 0..at {
                if i + 1 == at || mask >> i & 1 == 1 {
                    batches.push(order[start..=i].to_vec());
                    start = i + 1;
                }
            }
            run_history(initial, &batches, universe, probes, counters);
        }
        return;
    }
    for i in at..order.len() {
        order.swap(at, i);
        permutations(initial, order, at + 1, universe, probes, counters);
        order.swap(at, i);
    }
}

pub fn verify() -> Value {
    let universe = universe();
    let probes = absent_probes();
    let mut counters = Counters::default();
    let total_masks = 1usize << universe.len();
    for mask in 0..total_masks {
        let initial: Vec<Key> = universe
            .iter()
            .enumerate()
            .filter_map(|(idx, key)| ((mask >> idx) & 1 == 1).then_some(key.clone()))
            .collect();
        if initial.len() > MAX_SEED {
            continue;
        }
        let mut remaining: Vec<Key> = universe
            .iter()
            .enumerate()
            .filter_map(|(idx, key)| ((mask >> idx) & 1 == 0).then_some(key.clone()))
            .collect();
        assert!(!remaining.is_empty());
        let expected = (1..=remaining.len()).product::<usize>() << (remaining.len() - 1);
        let before = counters.histories;
        permutations(
            &initial,
            &mut remaining,
            0,
            &universe,
            &probes,
            &mut counters,
        );
        assert_eq!(counters.histories - before, expected);
    }
    assert!(counters.histories > 0);
    assert!(
        counters.histories_repeated_source > 0,
        "repeated source covered"
    );
    assert!(
        counters.histories_destination_source > 0,
        "destination becomes source covered"
    );
    assert!(
        counters.histories_unrelated_sources > 0,
        "unrelated sources sharing a mixed pack covered"
    );
    assert!(
        counters.nonmember_multi_matches > 0,
        "nonmember multi-match allowed"
    );
    assert!(counters.absent_checks > 0);
    json!({
        "model": "one base with 0..4 old keys, five degree<=1 byte suffixes over F_337, admission packs up to eight",
        "universe": universe,
        "absent_probes": probes,
        "all_checks": true,
        "counters": {
            "histories": counters.histories,
            "batch_steps": counters.batch_steps,
            "rule_constructions": counters.rule_constructions,
            "source_member_exclusions": counters.source_member_exclusions,
            "lookup_checks": counters.lookup_checks,
            "absent_checks": counters.absent_checks,
            "max_batch": counters.max_batch,
            "max_rules_on_node": counters.max_rules_on_node,
            "max_path_hops": counters.max_path_hops,
            "max_rule_checks": counters.max_rule_checks,
            "histories_repeated_source": counters.histories_repeated_source,
            "histories_destination_source": counters.histories_destination_source,
            "histories_unrelated_sources": counters.histories_unrelated_sources,
            "batches_unrelated_sources": counters.batches_unrelated_sources,
            "nonmember_multi_matches": counters.nonmember_multi_matches
        },
        "limits": [
            "constructed tiny universe only; not a production engine, price, hardware timing, qualification, promotion or deployment claim",
            "single base page and fixed five-key universe; every proper initial subset and every ordered completion are enumerated",
            "rules are abstractly resident; storage geometry, origin pointers and physical reads are not modeled here"
        ]
    })
}
