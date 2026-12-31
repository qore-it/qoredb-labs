//! Offline item and read accounting. Nothing here supplies a reader address.
use super::{
    items::{Items, compare},
    solver::{self, Goal, Step},
};
use crate::next::{
    Blob, Head, INDEX_BANK_BYTES, banks,
    disk::digest,
    tree::{
        Node, compact,
        pleat::{
            LAST_AGE, PIN_BYTES,
            replay::{Choice, Schedule},
        },
        tuck::Capture,
    },
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const ENVELOPE: u64 = (banks::HEADER + 1 + PIN_BYTES) as u64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Charge {
    Free,
    Rows,
    Pins,
    RowsPins,
    Literals,
    Wire,
}

impl Charge {
    pub const ALL: [Self; 6] = [
        Self::Free,
        Self::Rows,
        Self::Pins,
        Self::RowsPins,
        Self::Literals,
        Self::Wire,
    ];

    fn size(self, items: Items) -> u64 {
        ENVELOPE
            + match self {
                Self::Free => 0,
                Self::Rows => items.rows,
                Self::Pins => items.pins,
                Self::RowsPins => items.rows + items.pins,
                Self::Literals => items.rows + items.links,
                Self::Wire => items.rows + items.links + items.tags,
            }
    }
}

struct Version {
    phase: usize,
    revision: u64,
    full: u64,
    reads: [u64; 2],
    alternatives: [Option<Items>; 3],
}

impl Version {
    fn step(&self, charge: Charge) -> Step {
        let mut sizes = [None; 4];
        sizes[0] = Some(self.full);
        for (k, alt) in self.alternatives.iter().enumerate() {
            sizes[k + 1] = alt.map(|items| charge.size(items));
        }
        Step {
            phase: self.phase,
            reads: self.reads,
            sizes,
        }
    }
}

#[derive(Default)]
struct Home {
    current: Option<Blob>,
    recent: VecDeque<Node>,
    versions: Vec<Version>,
}

#[derive(Default)]
pub(super) struct Catalog {
    homes: BTreeMap<u64, Home>,
    pub candidates: [u64; 2],
    pub reads: [u64; 2],
    pub fresh: [u64; 2],
    pub changes: [u64; 2],
    pub crossing_reads: u64,
}

impl Catalog {
    pub fn observe(&mut self, phase: usize, head: &Head, capture: &Capture) {
        let mut seen = BTreeSet::new();
        for pin in &capture.reads {
            let pair = pin.id / 2;
            let home = self.homes.get_mut(&pair).expect("read before allocation");
            assert_eq!(home.current.as_ref(), Some(pin));
            if seen.insert(pair) {
                let last = home.versions.last_mut().unwrap();
                last.reads[phase] += 1;
                self.reads[phase] += 1;
                self.crossing_reads += u64::from(last.phase != phase);
            }
        }
        for (pin, raw) in &capture.writes {
            let pair = pin.id / 2;
            let next = self.homes.len() as u64;
            let home = self.homes.entry(pair).or_default();
            if let Some(old) = &home.current {
                assert!(seen.contains(&pair));
                assert_eq!(old.id ^ 1, pin.id);
                assert!(old.revision < pin.revision);
            } else {
                assert_eq!(pair, next);
                self.fresh[phase] += 1;
            }
            assert_eq!(pin.revision, head.revision);
            assert_eq!(pin.digest, digest(raw));
            let bytes = banks::unframe(head.domain, pin, raw.clone()).unwrap();
            let target = compact::decode(&bytes).unwrap();
            let mut alternatives = [None; 3];
            for (i, source) in home.recent.iter().enumerate() {
                assert_eq!(target.level, source.level);
                let items = compare(source, &target);
                assert!(items.pins <= items.links);
                assert!(Charge::Wire.size(items) <= INDEX_BANK_BYTES);
                alternatives[i] = Some(items);
                self.candidates[phase] += 1;
            }
            assert!(pin.bytes < INDEX_BANK_BYTES);
            home.versions.push(Version {
                phase,
                revision: pin.revision,
                full: pin.bytes + 1,
                reads: [0; 2],
                alternatives,
            });
            home.current = Some(pin.clone());
            home.recent.push_front(target);
            home.recent.truncate(usize::from(LAST_AGE));
            self.changes[phase] += 1;
        }
        assert_eq!(self.homes.len() as u64, head.pairs);
    }

    pub fn optimize(&self, charge: Charge, goal: Goal) -> Outcome {
        let mut result = Outcome::default();
        for (&pair, home) in &self.homes {
            let steps: Vec<_> = home.versions.iter().map(|v| v.step(charge)).collect();
            let plan = solver::solve(&steps, goal);
            let mut anchor = None;
            let mut check = [0u64; 2];
            for (i, (&age, version)) in plan.ages.iter().zip(&home.versions).enumerate() {
                if age == 0 {
                    anchor = Some(i);
                }
                let base = anchor.unwrap();
                assert_eq!(i - base, age);
                let selected = steps[i].sizes[age].unwrap();
                let extra = if age == 0 {
                    0
                } else {
                    home.versions[base].full
                };
                let entry = &mut result.interval[version.phase];
                entry.output += selected;
                entry.ages[age] += 1;
                if age == 0 {
                    entry.full += selected;
                } else {
                    let parts = version.alternatives[age - 1].unwrap();
                    entry.rows += parts.rows;
                    entry.links += parts.links;
                    entry.pins += parts.pins;
                    entry.tags += parts.tags;
                    entry.larger += u64::from(selected >= version.full);
                }
                check[version.phase] += 2 * selected;
                for (j, &count) in version.reads.iter().enumerate() {
                    check[j] += count * (selected + extra);
                    result.interval[j].input += count * (selected + extra);
                    result.interval[j].base_reads += count * extra;
                }
                if charge == Charge::Wire {
                    let choice = Choice {
                        age: age as u8,
                        base_revision: home.versions[base].revision,
                        bytes: selected,
                    };
                    assert!(
                        result
                            .schedule
                            .insert((version.revision, pair), choice)
                            .is_none()
                    );
                }
            }
            assert_eq!(check, plan.costs);
        }
        for (bill, expected) in result.interval.iter().zip(self.changes) {
            assert_eq!(bill.ages.iter().sum::<u64>(), expected);
            if charge == Charge::Wire {
                assert_eq!(
                    bill.output,
                    bill.full
                        + (expected - bill.ages[0]) * ENVELOPE
                        + bill.rows
                        + bill.links
                        + bill.tags
                );
            }
        }
        result
    }
}

#[derive(Default)]
pub(super) struct Outcome {
    pub interval: [Bill; 2],
    pub schedule: Schedule,
}

#[derive(Default)]
pub(super) struct Bill {
    pub ages: [u64; 4],
    pub input: u64,
    pub base_reads: u64,
    pub output: u64,
    pub full: u64,
    pub rows: u64,
    pub links: u64,
    pub pins: u64,
    pub tags: u64,
    pub larger: u64,
}

impl Bill {
    pub fn cost(&self) -> u64 {
        self.input + 2 * self.output
    }
}
