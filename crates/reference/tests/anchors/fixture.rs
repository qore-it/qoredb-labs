//! Fixed-slot anchor fixture derived from the reopened branch history.
use super::history::History;
use qoredb::{BranchCut, BranchOrder, TransactionOutcome, TransactionRequest};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write};

type Updates = BTreeMap<String, String>;
type Slots = BTreeMap<u16, (u64, Updates)>;

// Keep random StoreId bytes at a fixed JSON width.
struct Fixed;
impl serde_json::ser::Formatter for Fixed {
    fn write_u8<W: Write + ?Sized>(&mut self, writer: &mut W, value: u8) -> io::Result<()> {
        write!(writer, "{value:3}")
    }
}

fn json(value: &impl Serialize) -> String {
    let mut out = Vec::new();
    value
        .serialize(&mut serde_json::Serializer::with_formatter(&mut out, Fixed))
        .unwrap();
    String::from_utf8(out).unwrap()
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Decision {
    pub outcome: TransactionOutcome,
    pub order: Option<BranchOrder>,
    pub intent: String,
}

pub(super) fn intent(tip: &BranchCut, base: u64, request: &TransactionRequest) -> String {
    sha256_hex(json(&(tip.store_id, tip.branch_id, base, request)).as_bytes())
}

pub(super) fn slot(side: bool, receipt: bool, key: &str) -> u16 {
    let base = match (side, receipt) {
        (false, false) => 0,
        (false, true) => 64,
        (true, false) => 128,
        (true, true) => 192,
    };
    let hash = sha256_hex(key.as_bytes());
    base + (u16::from_str_radix(&hash[..4], 16).unwrap() & 63)
}

struct Planned {
    key: (u64, u64),
    side: bool,
    id: String,
    receipt: String,
    events: Slots,
}

pub(super) fn submissions(h: &History) -> Vec<Slots> {
    let mut planned = Vec::new();
    for (side, tip, items, feed) in [
        (false, &h.main, &h.main_items, &h.main_feed),
        (true, &h.side, &h.side_items, &h.side_feed),
    ] {
        let mut groups = feed.iter();
        let mut seen = BTreeSet::new();
        for item in items {
            assert_eq!(item.id, item.request.request_id);
            assert_eq!(item.id, item.outcome.request_id);
            assert_eq!(item.outcome.store_id, tip.store_id);
            assert_eq!(item.outcome.base, Some(item.base));
            assert_eq!(item.order.is_some(), side);
            let order = item.order.map_or_else(
                || {
                    (
                        item.outcome
                            .sequence
                            .unwrap_or(item.outcome.checked_through),
                        0,
                    )
                },
                |o| (o.main, o.serial),
            );
            let mut events: Slots = BTreeMap::new();
            if let Some(seq) = item.outcome.sequence {
                let tx = groups.next().expect("feed exhausted");
                assert!(seen.insert(tx.sequence));
                assert_eq!(tx.sequence, seq);
                assert_eq!(tx.request_id, item.id);
                assert_eq!(tx.store_id, tip.store_id);
                assert_eq!(tx.origin, tip.branch);
                assert_eq!(tx.origin_id, tip.branch_id);
                assert_eq!(tx.events.len() as u16, item.outcome.events);
                assert_eq!(tx.events.len(), item.request.mutations.len());
                if side {
                    assert_eq!(Some(tx.order), item.order);
                } else {
                    assert_eq!(
                        tx.order,
                        BranchOrder {
                            main: seq,
                            serial: 0,
                        }
                    );
                }
                for (ordinal, (mutation, event)) in
                    item.request.mutations.iter().zip(&tx.events).enumerate()
                {
                    assert_eq!(event.origin, tip.branch);
                    assert_eq!(event.origin_id, tip.branch_id);
                    assert_eq!(event.version.id.transaction, seq);
                    assert_eq!(event.version.id.ordinal, ordinal as u16);
                    assert_eq!(event.version.entity, mutation.entity);
                    assert_eq!(event.version.operation, mutation.operation);
                    assert_eq!(event.version.event_time, mutation.event_time);
                    let slot = slot(side, false, &event.version.entity);
                    let entry = events.entry(slot).or_insert_with(|| (seq, BTreeMap::new()));
                    assert_eq!(entry.0, seq);
                    assert!(
                        entry
                            .1
                            .insert(event.version.entity.clone(), json(event))
                            .is_none()
                    );
                }
            }
            let decision = Decision {
                outcome: item.outcome.clone(),
                order: item.order,
                intent: intent(tip, item.base, &item.request),
            };
            planned.push(Planned {
                key: order,
                side,
                id: item.id.clone(),
                receipt: json(&decision),
                events,
            });
        }
        assert!(groups.next().is_none());
        let expected: BTreeSet<u64> = feed.iter().map(|tx| tx.sequence).collect();
        assert_eq!(seen, expected);
    }
    assert_eq!(planned.len(), 52);
    planned.sort_by_key(|p| p.key);
    assert!(matches!(
        planned.last(),
        Some(p) if !p.side && p.id == "rq/0036"
    ));
    let mut main = 0;
    let mut positions = BTreeSet::new();
    let mut out = Vec::with_capacity(planned.len());
    for (index, p) in planned.into_iter().enumerate() {
        let (observed, serial) = p.key;
        if serial == 0 {
            main = observed;
        } else {
            assert_eq!(main, observed);
        }
        let ordinal = index as u64 + 1;
        assert!(positions.insert(ordinal));
        let mut slots = p.events;
        let receipt_slot = slot(p.side, true, &p.id);
        let mut receipt = BTreeMap::new();
        receipt.insert(p.id, p.receipt);
        assert!(slots.insert(receipt_slot, (ordinal, receipt)).is_none());
        out.push(slots);
    }
    assert_eq!(positions, (1..=52).collect());
    out
}

pub(super) fn plaintext_logical_bytes(h: &History) -> u64 {
    h.main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|tx| &tx.events)
        .map(|event| event.version.operation.payload().map_or(0, str::len) as u64)
        .sum()
}
