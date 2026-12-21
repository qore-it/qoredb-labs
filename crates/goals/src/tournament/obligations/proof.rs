//! Independent finite checks for shared predecessor evidence, checked images
//! and the composed eight-position decision. No production proof is claimed.
use super::FRESH;
use crate::GoalError;
use serde_json::{Value, json};

mod compose;
mod images;
mod journal;

use super::super::{
    Refusal, Task,
    protocol::{Anchor, Applied},
};

pub(super) type Four = [u8; 4];
pub(super) type Result<T> = std::result::Result<T, GoalError>;
pub(super) type Attempt<T> = std::result::Result<T, Refusal>;

pub(super) fn ensure(ok: bool, message: &str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(GoalError::Invalid(message.into()))
    }
}

pub(super) fn refused(error: Refusal) -> GoalError {
    GoalError::Invalid(format!("unexpected refusal: {error:?}"))
}

pub(super) fn valid_order(order: Four) -> bool {
    let mut sorted = order;
    sorted.sort_unstable();
    sorted == [0, 1, 2, 3]
}

pub(super) fn orders() -> Vec<Four> {
    let mut out = Vec::with_capacity(24);
    for a in 0u8..4 {
        for b in 0u8..4 {
            if b == a {
                continue;
            }
            for c in 0u8..4 {
                if c == a || c == b {
                    continue;
                }
                out.push([a, b, c, 6 - a - b - c]);
            }
        }
    }
    out
}

pub(super) fn state_pairs() -> Vec<(Four, Four)> {
    const P: [(u8, u8); 6] = [(0, 0), (0, 1), (0, 2), (1, 1), (2, 1), (2, 2)];
    let mut out = Vec::with_capacity(1296);
    for &a in &P {
        for &b in &P {
            for &c in &P {
                for &d in &P {
                    out.push(([a.0, b.0, c.0, d.0], [a.1, b.1, c.1, d.1]));
                }
            }
        }
    }
    out
}

pub(super) fn mix(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3);
    }
    hash
}

pub(super) const DIGEST_SEED: u64 = 0xcbf29ce484222325;

/// D074 `install` transition restricted to materialized roots.
pub(super) fn apply(task: Task, anchor: Anchor, order: Four, decisions: Four) -> Attempt<Applied> {
    if !valid_order(order) {
        return Err(Refusal::Invalid);
    }
    let mut receipt_by_id = [0; 4];
    let mut root = anchor.cut;
    let mut feed = [None; 4];
    for (i, id) in order.into_iter().enumerate() {
        receipt_by_id[id as usize] = i as u8 + 1;
        if decisions[i] == 0 {
            let key = task.actions[id as usize].write.ok_or(Refusal::Invalid)?;
            feed[i] = Some((id, key));
            root[key as usize] = 1;
        }
    }
    Ok(Applied {
        decisions,
        receipt_by_id,
        feed,
        root,
    })
}

pub(super) fn check() -> Result<Value> {
    let predecessor = journal::check()?;
    let checked_images = images::check()?;
    let composed = compose::check()?;
    let report = json!({
        "schema": "qoredb-goals/obligations-proof/v1",
        "tasks": FRESH.map(|t| t.name),
        "predecessor_journal": predecessor,
        "checked_images": checked_images,
        "composed_eight": composed,
        "limitations": [
            "finite executable model over six fresh four-action tasks, three splits and bounded states/orders; not a production proof",
            "journal is one immutable verified full predecessor bound to voter, parent, epoch, cut and requested order; it does not supply another voter, a field write or a missing owner",
            "checked images are scoped to one participant, one materialized fields=false cut and one order; they are not independent voter evidence or field delivery",
            "eight-slot composition uses disjoint key namespaces, a fixed interleaving cross-product and explicit per-slot category/window bounds; it is not a liveness or consensus proof"
        ]
    });
    ensure(
        serde_json::to_vec(&report)?.len() <= 8 << 10,
        "obligation proof exceeds 8 KiB",
    )?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn obligation_proof_is_compact_and_reports_independent_controls() {
        let report = check().expect("bounded obligation proof");
        let raw = serde_json::to_vec(&report).unwrap();
        assert!(raw.len() <= 8 << 10);
        assert_eq!(report["schema"], "qoredb-goals/obligations-proof/v1");
        assert_eq!(
            report["tasks"],
            json!([
                "bypass",
                "stair",
                "duet",
                "fork_join",
                "collision",
                "correction"
            ])
        );
        let journal: &Value = &report["predecessor_journal"];
        assert!(journal["ordered_cases"].as_u64().unwrap() > 100_000);
        assert!(journal["corrupt_rejected"].as_u64().unwrap() > 0);
        assert!(journal["parent_changed_cases"].as_u64().unwrap() > 0);
        let images_report: &Value = &report["checked_images"];
        assert_eq!(
            images_report["oracle_equal"].as_u64().unwrap(),
            images_report["cases"].as_u64().unwrap()
        );
        assert!(images_report["collision_cases"].as_u64().unwrap() > 0);
        let composed_report: &Value = &report["composed_eight"];
        assert_eq!(composed_report["max_union"].as_u64().unwrap(), 8);
        assert!(composed_report["ninth_rejected"].as_u64().unwrap() > 0);
    }
}
