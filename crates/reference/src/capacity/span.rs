use super::{
    Arm, Case, lifecycle,
    meter::{Delta, Flush, delta},
    probes::Trace,
    publish,
};
use crate::{Result, mkdir, ns, write};
use qoredb::quorum::{Batch, Deposit, Mode, Preparation, Transaction};
use qoredb_reference::{checked, local::Local};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{path::Path, time::Instant};

pub(super) const PLAN: &[u8] = include_bytes!("../../../../docs/research/span-plan.json");
pub(super) const NOTE: &[u8] = include_bytes!("../../../../docs/research/span-protocol.md");

pub(super) fn cases() -> Vec<Case> {
    let mut result = vec![];
    let mut arms = [Arm::Four, Arm::Eight, Arm::Log, Arm::Span];
    for (repeat, periods) in [
        &[160000, 100000, 60000][..],
        &[60000, 100000, 160000],
        &[100000, 160000, 60000],
        &[100000],
    ]
    .into_iter()
    .enumerate()
    {
        for &period_us in periods {
            result.extend(arms.map(|arm| Case {
                arm,
                period_us,
                warm: 0,
                groups: if repeat == 3 { 48 } else { 16 },
                repeat: (repeat % 3) as u64,
            }));
            arms.rotate_left(1);
        }
    }
    result
}

pub fn study(root: &Path) -> Result<Value> {
    mkdir(root)?;
    let seeds = lifecycle::establish(root, 0)?;
    write(&root.join("prefix.json"), &seeds)?;
    let rows = cases()
        .into_iter()
        .map(|case| lifecycle::measure(root, &seeds, case))
        .collect::<Result<_>>()?;
    publish(root, &seeds, "span", rows, None)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Pair {
    pub build: u64,
    pub first_ack: u64,
    pub early_flush: Option<Flush>,
    pub identity: Option<String>,
    pub deposits: Vec<Deposit>,
    pub decision: Delta,
    pub intermediate: Trace,
}

pub(super) struct Close {
    pub batch: Batch,
    pub proposal: u64,
    pub ack: u64,
    build: u64,
    first_ack: u64,
    early_flush: Option<Flush>,
    identity: Option<String>,
    deposits: Vec<Deposit>,
    decision: Delta,
}

impl Close {
    pub fn evidence(self, intermediate: Trace) -> Pair {
        Pair {
            build: self.build,
            first_ack: self.first_ack,
            early_flush: self.early_flush,
            identity: self.identity,
            deposits: self.deposits,
            decision: self.decision,
            intermediate,
        }
    }
}

pub(super) fn close(db: &mut Local, arm: Arm, tx: &[Transaction], clock: Instant) -> Result<Close> {
    let build = ns(clock);
    let mut identity = None;
    let mut deposits = vec![];
    let mut early_flush = None;
    let mut first_ack = None;
    let mode = match arm {
        Arm::Log => Some(Preparation::Log),
        Arm::Span => Some(Preparation::Span),
        _ => None,
    };
    let prepared = if let Some(mode) = mode {
        let p = checked(db.service().prepare_ordered(mode, tx))?;
        identity = Some(p.identity().to_owned());
        deposits = p.deposits().to_vec();
        Some(p)
    } else {
        None
    };
    let before = db.traffic()?;
    let proposal = ns(clock);
    let batch = if let Some(p) = prepared {
        checked(db.service_mut().decide_prepared(p))?
    } else if arm == Arm::Four {
        let mut batch = checked(db.service_mut().certify(Mode::Ordered, &tx[..4]))?;
        first_ack = Some(ns(clock));
        early_flush = Some(Flush::run(db, clock)?);
        let second = checked(db.service_mut().certify(Mode::Ordered, &tx[4..]))?;
        batch.outcomes.extend(second.outcomes);
        batch.reused.extend(second.reused);
        batch
    } else {
        checked(db.service_mut().certify_window(tx))?
    };
    let ack = ns(clock);
    let decision = delta(&before, &db.traffic()?);
    Ok(Close {
        batch,
        build,
        proposal,
        ack,
        first_ack: first_ack.unwrap_or(ack),
        early_flush,
        identity,
        deposits,
        decision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_later_blind_write_links_to_the_earlier_position_not_the_input_cut() {
        use crate::oracle::Oracle;
        use qoredb::handoff::branches::{Action, Edit, Request, Select, Write};
        let temp = tempfile::tempdir().unwrap();
        let mut db = Local::create(&temp.path().join("db"), [1, 2, 3]).unwrap();
        let mut model = Oracle::new();
        let old = qoredb_reference::view(db.service(), 0, 0, None).unwrap();
        let mut tx = vec![];
        for id in 1..=8 {
            let mut t = db.service().begin(0, 0, id).unwrap();
            t.put(0, 1, "red").unwrap();
            tx.push(t);
            let intent = Request {
                id,
                base: old.clone(),
                action: Action::Update(vec![Write {
                    key: 0,
                    time: 1,
                    edit: Edit::Put("red".into()),
                }]),
            };
            model.accept(id, &intent);
        }
        let p = db
            .service()
            .prepare_ordered(Preparation::Span, &tx)
            .unwrap();
        assert!(model.point(&old, 0, Select::Latest).is_none());
        db.service_mut().decide_prepared(p).unwrap();
        for cut in 1..=8 {
            let view = qoredb_reference::view(db.service(), 0, 0, Some(cut)).unwrap();
            let found = model.point(&view, 0, Select::Latest).unwrap();
            assert_eq!(
                found.previous.map(|x| x.transaction),
                (cut > 1).then_some(cut - 1)
            );
            let actual = db
                .service()
                .read(0, qoredb::quorum::Read::Point(view, 0, Select::Latest))
                .unwrap();
            let qoredb::quorum::Answer::Point(point) = actual else {
                panic!("missing point")
            };
            assert_eq!(point.document, Some(found));
        }
    }
    #[test]
    fn comparison_covers_both_controls_at_each_offer() {
        let grid = cases();
        assert_eq!(grid.len(), 40);
        for row in grid.as_chunks::<4>().0 {
            for arm in [Arm::Four, Arm::Eight, Arm::Log, Arm::Span] {
                assert_eq!(row.iter().filter(|c| c.arm == arm).count(), 1);
            }
            assert!(row.iter().all(|c| c.width() == 8
                && c.period() == row[0].period()
                && c.end() == row[0].end()));
        }
        assert_eq!(grid[39].end(), 408);
    }
}
