//! Admission screen for direct routing on a single surviving site.
use qoredb::{
    BranchCut, BranchTransaction, BranchVersion, Condition, Selector, TransactionOutcome,
    TransactionRequest, VersionId,
};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[path = "crossbar/bank.rs"]
mod bank;
#[path = "crossbar/faults.rs"]
mod faults;
#[path = "crossbar/history.rs"]
mod history;
#[path = "crossbar/layout.rs"]
mod layout;
#[path = "crossbar/routing.rs"]
mod routing;
#[path = "crossbar/scale.rs"]
mod scale;
use history::History;
use layout::*;
use routing::*;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/crossbar-protocol.md");
const MISSING: &str = "not-recorded";

struct Case {
    cut: BranchCut,
    query: Query,
    want: Answer,
}

impl Case {
    fn point(h: &History, cut: &BranchCut, key: &str, id: Option<VersionId>) -> Self {
        let selector = id.map_or(Selector::Latest, Selector::Exact);
        let point = h.store.branch_point(cut, key, selector).unwrap();
        let query = match id {
            None => Query::Latest(key.to_owned()),
            Some(id) => Query::Exact(key.to_owned(), id),
        };
        Self {
            cut: cut.clone(),
            query,
            want: Answer {
                point,
                ..Answer::default()
            },
        }
    }
}

fn corpus(h: &History) -> Vec<Case> {
    let mut keys = BTreeSet::from([MISSING]);
    for tx in h.main_feed.iter().chain(&h.side_feed) {
        for e in &tx.events {
            keys.insert(e.version.entity.as_str());
        }
    }
    let mut cases = vec![];
    for tip in [&h.main, &h.side] {
        for seq in 0..=tip.sequence {
            let pin = h.store.branch_pin(&tip.branch, Some(seq)).unwrap();
            for entity in &keys {
                cases.push(Case::point(h, &pin, entity, None));
            }
        }
        let page = h.store.branch_feed(tip, 0, Default::default()).unwrap();
        assert!(page.next.is_none());
        assert_eq!(page.items.len() as u64, tip.sequence);
        for tx in page.items {
            for event in &tx.events {
                let key = &event.version.entity;
                let id = event.version.id;
                let before = BranchCut {
                    sequence: tx.sequence - 1,
                    ..tip.clone()
                };
                cases.push(Case::point(h, &before, key, Some(id)));
                cases.push(Case::point(h, tip, key, Some(id)));
                cases.push(Case::point(h, tip, MISSING, Some(id)));
            }
            cases.push(Case {
                cut: tip.clone(),
                query: Query::Replay(tx.sequence),
                want: Answer {
                    transaction: Some(tx),
                    ..Answer::default()
                },
            });
        }
    }
    cases
}

#[derive(Default, Serialize, PartialEq)]
struct Counts {
    queries: usize,
    absent: usize,
    deletes: usize,
    inherited: usize,
    changed_intent_refused: usize,
    ideal_point_payload_contacts: usize,
    ideal_full_payload_contacts: usize,
    max_full_payload_contacts: usize,
}

#[derive(Default, Serialize)]
struct Run {
    counts: Counts,
    cost: BTreeMap<&'static str, Cost>,
}

impl Run {
    fn fetch(&mut self, image: &Image, grant: &Grant, cut: &BranchCut, q: &Query) -> Answer {
        let (name, contacts) = match q {
            Query::Latest(_) => ("latest", image.selected.grid.rows),
            Query::Exact(..) => ("exact", image.selected.grid.rows),
            Query::Outcome(_) => ("outcome", 1),
            Query::Full(_) => ("full", image.selected.grid.columns),
            Query::Replay(_) => ("replay", BANKS),
        };
        let packets = image.ask(grant, cut, q).unwrap();
        assert_eq!(packets.len(), contacts);
        let cost = self.cost.entry(name).or_default();
        let answer = image
            .selected
            .verify(grant, cut, q, &packets, cost)
            .unwrap();
        self.counts.queries += 1;
        self.counts.absent += usize::from(answer == Answer::default());
        answer
    }

    fn exercise(h: &History, image: &Image, cases: &[Case]) -> Self {
        let mut run = Self::default();
        let grant = image.selected.grant();
        for case in cases {
            let answer = run.fetch(image, &grant, &case.cut, &case.query);
            assert!(answer == case.want, "case {} disagrees", run.counts.queries);
            if let Some(value) = answer.point {
                run.counts.deletes += usize::from(value.version.operation.is_deleted());
                run.counts.inherited += usize::from(value.origin_id != case.cut.branch_id);
                run.counts.ideal_point_payload_contacts += 1;
            }
        }
        let ids = h
            .main_items
            .iter()
            .chain(&h.side_items)
            .map(|i| i.id.as_str())
            .chain([MISSING])
            .collect::<BTreeSet<_>>();
        for (tip, items, feed) in [
            (&h.main, &h.main_items, &h.main_feed),
            (&h.side, &h.side_items, &h.side_feed),
        ] {
            for &id in &ids {
                let receipt = run.fetch(image, &grant, tip, &Query::Outcome(id.into()));
                let full = run.fetch(image, &grant, tip, &Query::Full(id.into()));
                let expected = if tip == &h.main {
                    h.store.outcome(id).unwrap().map(|o| (o, None))
                } else {
                    h.store
                        .branch_outcome(&tip.branch, id)
                        .unwrap()
                        .map(|d| (d.outcome, Some(d.order)))
                };
                let returned = receipt
                    .decision
                    .as_ref()
                    .map(|d| (d.outcome.clone(), d.order));
                assert_eq!(returned, expected);
                assert_eq!(full.decision, receipt.decision);
                let tx = feed.iter().find(|tx| tx.request_id == id);
                assert_eq!(full.transaction.as_ref(), tx);
                if let Some(tx) = tx {
                    let owners = tx
                        .events
                        .iter()
                        .map(|e| image.selected.grid.bank(id, &e.version.entity))
                        .collect::<BTreeSet<_>>();
                    run.counts.ideal_full_payload_contacts += owners.len();
                    run.counts.max_full_payload_contacts =
                        run.counts.max_full_payload_contacts.max(owners.len());
                }
                let Some(item) = items.iter().find(|item| item.id == id) else {
                    assert!(receipt.decision.is_none() && full.input.is_none());
                    continue;
                };
                assert_eq!(full.input.as_ref(), tx.map(|_| &item.request));
                assert!(receipt.transaction.is_none() && receipt.input.is_none());
                let base = BranchCut {
                    sequence: item.base,
                    ..tip.clone()
                };
                let decision = receipt.decision.unwrap();
                assert_eq!(decision.retry(&base, &item.request).unwrap(), &item.outcome);
                assert_eq!(decision.order, item.order);
                let mut changed = item.request.clone();
                changed.conditions.push(Condition::Head {});
                assert!(decision.retry(&base, &changed).is_err());
                let wrong_base = BranchCut {
                    sequence: item.base ^ 1,
                    ..base.clone()
                };
                assert!(decision.retry(&wrong_base, &item.request).is_err());
                let other = if tip == &h.main { &h.side } else { &h.main };
                let wrong_owner = BranchCut {
                    sequence: item.base,
                    ..other.clone()
                };
                assert!(decision.retry(&wrong_owner, &item.request).is_err());
                run.counts.changed_intent_refused += 3;
                if !changed.mutations.is_empty() {
                    changed = history::changed_intent(item.request.clone());
                    assert!(decision.retry(&base, &changed).is_err());
                    run.counts.changed_intent_refused += 1;
                }
            }
        }
        assert!(run.counts.deletes > 0 && run.counts.inherited > 0 && run.counts.absent > 0);
        assert_eq!(
            run.counts.ideal_full_payload_contacts,
            image.work.event_fragments
        );
        for cost in run.cost.values() {
            if cost.max_contacts > 1 {
                assert_eq!(cost.over_cpu, cost.queries);
            }
        }
        run
    }
}

fn layout_report(h: &History, rows: usize, cases: &[Case]) -> Value {
    let mut image = Image::build(h, rows, Snapshot::Complete);
    let before = Run::exercise(h, &image, cases);
    let faults = faults::challenge(h, &mut image, rows);
    let after = Run::exercise(h, &image, cases);
    assert_eq!(encode(&before), encode(&after));
    json!({
        "grid":image.selected.grid, "construction": image.work, "faults":faults,
        "per_generation":before, "matched_generations":2
    })
}

#[test]
fn compare_disjoint_layouts_on_one_history() {
    let h = history::build();
    let cases = corpus(&h);
    let layouts = [1, 2, 4].map(|n| layout_report(&h, n, &cases));
    println!(
        "\nQOREDB_CROSSBAR_ROUTES {}",
        json!({
            "schema":"qoredb-reference/crossbar-routes/v1",
            "protocol_sha256":sha256_hex(PROTOCOL),
            "synthetic":true, "qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"hardware_timing":false,
            "layouts":layouts,"planning":scale::bounds()
        })
    );
}
