//! Logical dependency trace. The fence supplies a trusted, complete owner directory.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::{EMPTY_RANGE, Hit, Region, Row, full_rank, two_matches};

#[path = "trace/rounds.rs"]
mod rounds;

const SPLIT: u64 = 3;
const HEAD: u64 = 6;
type State = [Row; 10];
type Write = (usize, i64, i64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
enum Owner {
    Parent,
    Left,
    Right,
}

fn route(tx: u64, key: usize) -> Owner {
    match (tx <= SPLIT, key < 4) {
        (true, _) => Owner::Parent,
        (false, true) => Owner::Left,
        (false, false) => Owner::Right,
    }
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Cuts {
    range: u64,
    text: u64,
    predicate: u64,
}

impl Cuts {
    fn starts(self) -> [u64; 3] {
        [self.range, self.text, self.predicate]
    }

    fn required(self) -> Vec<Owner> {
        let mut owners = vec![];
        if self.starts().iter().any(|c| *c < SPLIT) {
            owners.push(Owner::Parent);
        }
        if self.starts().iter().any(|c| *c < HEAD) {
            owners.extend([Owner::Left, Owner::Right]);
        }
        owners
    }
}

#[derive(Clone, Copy)]
struct Edge {
    before: Row,
    after: Row,
}

struct History {
    input: Vec<Vec<Write>>,
    log: Vec<Vec<(usize, Edge)>>,
    current: State,
    effective: [i64; HEAD as usize],
}

impl History {
    fn seed() -> State {
        let mut rows = State::default();
        rows[..6].copy_from_slice(&two_matches(2));
        rows
    }

    fn new(shape: &str) -> Self {
        let input = match shape {
            "hot" => vec![
                vec![(5, 1, 0)],
                vec![(5, 2, 0)],
                vec![(3, 14, 0)],
                vec![(3, 0, 0), (5, 2, 0)],
                vec![(5, 3, 0)],
                vec![(5, 2, 0)],
            ],
            "disjoint" => vec![
                vec![(5, 1, 0)],
                vec![(6, 1, 0)],
                vec![(7, 1, 0)],
                vec![(2, 1, 0), (8, 1, 0)],
                vec![(9, 1, 0)],
                vec![(4, 1, 0)],
            ],
            "late" => vec![
                vec![(5, 2, 0)],
                vec![(6, 2, 0)],
                vec![(6, 1, 0)],
                vec![(2, 1, 0), (5, 1, 0)],
                vec![(0, 12, 1)],
                vec![(6, 2, 0)],
            ],
            _ => unreachable!(),
        };
        let mut rows = Self::seed();
        let mut log = vec![];
        for (i, batch) in input.iter().enumerate() {
            let mut changes = vec![];
            for &(key, len, tf) in batch {
                let after = Row::new(i as u64 + 1, len, tf);
                let before = std::mem::replace(&mut rows[key], after);
                changes.push((key, Edge { before, after }));
            }
            log.push(changes);
        }
        assert_eq!(log.len(), HEAD as usize);
        let children: BTreeSet<_> = log[SPLIT as usize]
            .iter()
            .map(|(key, e)| route(e.after.version, *key))
            .collect();
        assert_eq!(children, BTreeSet::from([Owner::Left, Owner::Right]));
        let mut effective = [1, 2, 3, 4, 5, 6];
        if shape == "late" {
            effective[4] = -1;
        }
        Self {
            input,
            log,
            current: rows,
            effective,
        }
    }

    // Full replay from requests, not from the compressed evidence.
    fn at(&self, cut: u64) -> State {
        let mut rows = Self::seed();
        for (i, batch) in self.input[..cut as usize].iter().enumerate() {
            for &(key, len, tf) in batch {
                rows[key] = Row::new(i as u64 + 1, len, tf);
            }
        }
        rows
    }

    fn exact(&self, cuts: Cuts) -> Answer {
        let rows = self.at(HEAD);
        let live = EMPTY_RANGE
            .filter(|&k| rows[k].live())
            .map(|k| (k, rows[k]))
            .collect();
        let touched = self.input[cuts.predicate as usize..]
            .iter()
            .flatten()
            .any(|(key, _, _)| EMPTY_RANGE.contains(key));
        Answer {
            live,
            touched,
            hit: full_rank(&rows),
        }
    }

    fn latest_effective(&self, key: usize) -> Row {
        let initial = Self::seed()[key];
        self.input
            .iter()
            .zip(self.effective)
            .enumerate()
            .filter_map(|(i, (batch, time))| {
                let &(_, len, tf) = batch.iter().find(|w| w.0 == key)?;
                Some((time, Row::new(i as u64 + 1, len, tf)))
            })
            .chain([(0, initial)])
            .max_by_key(|(time, row)| (*time, row.version))
            .unwrap()
            .1
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Answer {
    live: BTreeMap<usize, Row>,
    touched: bool,
    hit: Hit,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
enum Fault {
    None,
    MissingRight,
    StaleRight,
}

#[derive(Debug, Default, Serialize)]
struct Work {
    decisions: usize,
    mutations: usize,
    prep_updates: usize,
    retained: usize,
    served: usize,
    owners: Vec<Owner>,
    fallback_slots: usize,
    adaptive_contacts: usize,
    adaptive_depth: usize,
    eager_depth: usize,
    eager_extra_slots: usize,
}

type Records = BTreeMap<(Owner, u64, usize), Edge>;

fn shared(records: &mut Records, cuts: Cuts, key: usize, e: Edge) -> bool {
    let seq = e.after.version;
    let start = cuts.starts().into_iter().filter(|&cut| cut < seq).max();
    let Some(start) = start else { return false };
    let id = (route(seq, key), start, key);
    records.entry(id).or_insert(e).after = e.after;
    true
}

// Range and conflict consumers need the last touch, not every earlier value.
// Only the text consumer needs a before-image, anchored at its own start.
fn batched(records: &mut Records, cuts: Cuts, key: usize, e: Edge) -> bool {
    let seq = e.after.version;
    let for_text = seq > cuts.text;
    let watched = EMPTY_RANGE.contains(&key) && seq > cuts.predicate.min(cuts.range);
    if !for_text && !watched {
        return false;
    }
    let edge = records.entry((route(seq, key), 0, key)).or_insert(e);
    if for_text && edge.after.version <= cuts.text {
        edge.before = e.before;
    }
    edge.after = e.after;
    true
}

type Fold = fn(&mut Records, Cuts, usize, Edge) -> bool;

fn prepare(log: &[Vec<(usize, Edge)>], cuts: Cuts, fold: Fold) -> (Records, Work) {
    let mut records = Records::new();
    let mut work = Work {
        owners: cuts.required(),
        ..Work::default()
    };
    let earliest = *cuts.starts().iter().min().unwrap() as usize;
    for batch in &log[earliest..] {
        work.decisions += 1;
        for &(key, edge) in batch {
            work.mutations += 1;
            work.prep_updates += usize::from(fold(&mut records, cuts, key, edge));
        }
    }
    work.retained = records.len() + work.owners.len();
    (records, work)
}

fn request(history: &History, cuts: Cuts, fold: Fold, fault: Fault) -> (Option<Answer>, Work) {
    let base = history.at(cuts.range);
    let mut live: BTreeMap<_, _> = EMPTY_RANGE
        .filter(|&k| base[k].live())
        .map(|key| (key, base[key]))
        .collect();
    if cuts.range != HEAD {
        assert!(live.is_empty());
    }
    let text = history.at(cuts.text);
    let region = Region::new(&text, full_rank(&text).key);
    let (records, mut work) = prepare(&history.log, cuts, fold);
    work.adaptive_contacts = work.owners.len();
    work.adaptive_depth = usize::from(!work.owners.is_empty());
    work.eager_depth = work.adaptive_depth;
    work.eager_extra_slots = work.eager_depth * State::default().len();
    let mut replies = vec![];
    let mut accepted = Records::new();
    for &owner in &work.owners {
        if owner == Owner::Right && fault == Fault::MissingRight {
            continue;
        }
        replies.push(if owner == Owner::Right && fault == Fault::StaleRight {
            Owner::Parent
        } else {
            owner
        });
        work.served += 1;
        for (&id, &edge) in records.range((owner, 0, 0)..=(owner, HEAD, usize::MAX)) {
            work.served += 1;
            accepted.insert(id, edge);
        }
    }
    if replies != cuts.required() {
        return (None, work);
    }
    let mut touched = false;
    let mut tokens = 0;
    let mut docs = 0;
    let mut dirty = false;
    for ((_, _, key), Edge { before, after }) in accepted {
        if EMPTY_RANGE.contains(&key) {
            touched |= after.version > cuts.predicate;
            if after.version > cuts.range {
                if after.live() {
                    live.insert(key, after);
                } else {
                    live.remove(&key);
                }
            }
        }
        if after.version > cuts.text {
            dirty |= before.frequency > 0 || after.frequency > 0;
            tokens += after.length - before.length;
            docs += i64::from(after.live()) - i64::from(before.live());
        }
    }
    let hit = match region.rescore(tokens, docs) {
        Some(hit) if !dirty => hit,
        _ => {
            work.adaptive_depth += 1;
            work.adaptive_contacts += 2;
            work.fallback_slots = State::default().len();
            full_rank(&history.current)
        }
    };
    (Some(Answer { live, touched, hit }), work)
}

fn check_case(shape: &str, history: &History, cuts: Cuts, fault: Fault) {
    let expected = (fault == Fault::None).then(|| history.exact(cuts));
    let (combined, joint) = request(history, cuts, shared, fault);
    let (independent, control) = request(history, cuts, batched, fault);
    assert_eq!(combined, expected, "{shape} {cuts:?}");
    assert_eq!(independent, expected, "{shape} {cuts:?}");
    rounds::verify(cuts, &joint, &control);
    for work in [&joint, &control] {
        assert_eq!(
            work.decisions,
            (HEAD - *cuts.starts().iter().min().unwrap()) as usize
        );
        assert_eq!(
            work.adaptive_depth,
            work.eager_depth + usize::from(work.fallback_slots != 0)
        );
        if fault != Fault::None {
            assert!(work.owners.contains(&Owner::Right) && work.prep_updates > 0);
        }
    }
    println!(
        "discovery-trace {}",
        serde_json::json!({
            "shape": shape, "cuts": cuts, "fault": fault, "answered": expected.is_some(),
            "result": expected.map(|a| serde_json::json!({
                "range":a.live, "touched":a.touched, "winner":[a.hit.key as u64, a.hit.version],
                "score":[a.hit.numerator,a.hit.denominator]
            })),
            "shared": joint, "batched": control,
        })
    );
}

#[test]
fn ownership_change_dependency_trace() {
    for shape in ["hot", "disjoint", "late"] {
        let history = History::new(shape);
        assert_eq!(history.current, history.at(HEAD));
        if shape == "late" {
            assert_eq!(history.latest_effective(0).version, 0);
            assert_eq!(history.current[0].version, 5);
        }
        check_case(
            shape,
            &history,
            Cuts {
                range: HEAD,
                text: HEAD,
                predicate: HEAD,
            },
            Fault::None,
        );
        for [range, text, predicate] in [
            [0, 2, 4],
            [0, 4, 2],
            [2, 0, 4],
            [2, 4, 0],
            [4, 0, 2],
            [4, 2, 0],
        ] {
            let cuts = Cuts {
                range,
                text,
                predicate,
            };
            for fault in [Fault::None, Fault::MissingRight, Fault::StaleRight] {
                check_case(shape, &history, cuts, fault);
            }
        }
    }
}
