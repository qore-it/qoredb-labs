//! Abstract immutable-page Twine model: oldest-first outgoing rules, mixed
//! shared packs and exact terminal membership.

use super::math::{Q, eval_at, find_rule};
use std::collections::BTreeSet;

pub type Key = Vec<u8>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Priority {
    OldestFirst,
    NewestFirst,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub coordinate: u16,
    pub value: u16,
    pub code: u32,
    pub target: usize,
}

impl Rule {
    pub fn matches(&self, key: &[u8]) -> bool {
        eval_at(key, self.coordinate) == self.value
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub members: Vec<Key>,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug)]
pub struct Arena {
    pub nodes: Vec<Node>,
}

#[derive(Clone, Debug)]
pub struct Lookup {
    pub found: bool,
    pub stop: usize,
    pub path: Vec<usize>,
    pub rule_checks: usize,
}

#[derive(Clone, Debug)]
pub struct BatchReport {
    pub sources: Vec<usize>,
    pub target: usize,
    pub failed_before: Vec<usize>,
    pub comparisons: Vec<u64>,
}

impl Arena {
    pub fn new_base(members: Vec<Key>) -> Self {
        Self {
            nodes: vec![Node {
                members,
                rules: Vec::new(),
            }],
        }
    }

    pub fn contains(&self, key: &[u8]) -> bool {
        self.nodes
            .iter()
            .any(|node| node.members.iter().any(|member| member == key))
    }

    pub fn lookup_from(&self, start: usize, key: &[u8]) -> Lookup {
        self.lookup_with(start, key, Priority::OldestFirst)
    }

    pub fn lookup_with(&self, start: usize, key: &[u8], priority: Priority) -> Lookup {
        let mut at = start;
        let mut path = vec![at];
        let mut rule_checks = 0usize;
        let mut hops = 0usize;
        loop {
            let node = &self.nodes[at];
            let hit = match priority {
                Priority::OldestFirst => node.rules.iter().find(|rule| {
                    rule_checks += 1;
                    rule.matches(key)
                }),
                Priority::NewestFirst => node.rules.iter().rev().find(|rule| {
                    rule_checks += 1;
                    rule.matches(key)
                }),
            };
            match hit {
                Some(rule) => {
                    assert!(rule.target > at, "edge points forward");
                    at = rule.target;
                    path.push(at);
                    hops += 1;
                    assert!(hops <= self.nodes.len(), "acyclic forward path");
                }
                None => {
                    let found = self.nodes[at].members.iter().any(|member| member == key);
                    return Lookup {
                        found,
                        stop: at,
                        path,
                        rule_checks,
                    };
                }
            }
        }
    }

    pub fn route_stop(&self, start: usize, key: &[u8]) -> usize {
        let found = self.lookup_from(start, key);
        assert!(!found.found, "new key already installed");
        found.stop
    }

    pub fn admit_batch(&mut self, start: usize, batch: &[Key]) -> BatchReport {
        assert!(
            !batch.is_empty() && batch.len() <= 8,
            "arena batch size 1..=8"
        );
        let mut unique = BTreeSet::new();
        for key in batch {
            assert!(unique.insert(key.clone()), "distinct batch keys");
            assert!(!self.contains(key), "refuse duplicate admission");
        }
        let sources: Vec<usize> = batch
            .iter()
            .map(|key| self.route_stop(start, key))
            .collect();
        let target = self.nodes.len();
        let mut rules = Vec::with_capacity(batch.len());
        let mut failed_before = Vec::with_capacity(batch.len());
        let mut comparisons = Vec::with_capacity(batch.len());
        for (idx, key) in batch.iter().enumerate() {
            let source = sources[idx];
            let old = &self.nodes[source].members;
            let found = find_rule(key, old).expect("337 separates active occupancy");
            assert_eq!(
                found.code,
                u32::from(Q) * u32::from(found.coordinate) + u32::from(found.value)
            );
            for member in old {
                assert!(
                    eval_at(member, found.coordinate) != found.value,
                    "rule excludes unmodified prior source"
                );
            }
            assert_eq!(eval_at(key, found.coordinate), found.value);
            failed_before.push(found.failed_before);
            comparisons.push(found.comparisons);
            rules.push(Rule {
                coordinate: found.coordinate,
                value: found.value,
                code: found.code,
                target,
            });
        }
        for (idx, rule) in rules.iter().enumerate() {
            assert!(rule.target > sources[idx]);
            self.nodes[sources[idx]].rules.push(*rule);
        }
        self.nodes.push(Node {
            members: batch.to_vec(),
            rules: Vec::new(),
        });
        BatchReport {
            sources,
            target,
            failed_before,
            comparisons,
        }
    }
}
