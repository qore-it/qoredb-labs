//! Hold the entire input history and installation bill fixed in each comparison.
use super::*;
use Arm::{Ballot, BallotDraft, Carry, DirectDraft};

#[derive(Default)]
struct Counts {
    pairs: usize,
    order: usize,
    ack: usize,
    drain: usize,
}

impl Counts {
    fn include(&mut self, a: &Sample, b: &Sample) {
        self.pairs += 1;
        self.order += usize::from(b.ack_ns - b.ordering_ns < a.ack_ns - a.ordering_ns);
        self.ack += usize::from(b.ack_ns - b.start_ns < a.ack_ns - a.start_ns);
        self.drain += usize::from(b.drained_ns - b.start_ns < a.drained_ns - a.start_ns);
    }

    fn report(&self) -> Value {
        json!({"count":self.pairs,"order_wins":self.order,"ack_wins":self.ack,"drained_wins":self.drain})
    }
}

fn same(a: &Sample, b: &Sample) -> Result<()> {
    require(
        a.case.repeat == b.case.repeat
            && a.case.race == b.case.race
            && a.case.bytes == b.case.bytes
            && a.head == b.head
            && a.cuts == b.cuts
            && a.lagging_pages == b.lagging_pages
            && a.outcomes == b.outcomes
            && a.voters.iter().zip(&b.voters).all(|(l, r)| {
                l.ledger_bytes == r.ledger_bytes
                    && l.ledger_growth == r.ledger_growth
                    && l.projection_growth == r.projection_growth
            }),
        "paired inputs, history or stored frame bytes changed",
    )
}

pub(super) fn verify(samples: &[Sample]) -> Result<Value> {
    let mut reports = vec![];
    let (groups, tail) = samples.as_chunks::<4>();
    require(tail.is_empty(), "incomplete vote controls")?;
    for (bytes, race) in [(32, false), (472, false), (472, true)] {
        for (baseline, candidate) in [
            (Carry, Ballot),
            (Carry, DirectDraft),
            (Carry, BallotDraft),
            (DirectDraft, BallotDraft),
            (Ballot, BallotDraft),
        ] {
            let mut all = Counts::default();
            let mut before = Counts::default();
            let mut after = Counts::default();
            for group in groups
                .iter()
                .filter(|g| g[0].case.bytes == bytes && g[0].case.race == race)
            {
                let index = |arm| {
                    group
                        .iter()
                        .position(|s| s.case.arm == arm)
                        .ok_or_else(|| bad("missing paired arm"))
                };
                let (i, j) = (index(baseline)?, index(candidate)?);
                let (a, b) = (&group[i], &group[j]);
                same(a, b)?;
                all.include(a, b);
                if i < j {
                    before.include(a, b)
                } else {
                    after.include(a, b)
                }
            }
            require(
                all.pairs == 12 && before.pairs > 0 && after.pairs > 0,
                "unpaired order study",
            )?;
            reports.push(
                json!({"payload_bytes":bytes,"intervening":race,"control":baseline,
                "candidate":candidate,"all":all.report(),"control_first":before.report(),
                "candidate_first":after.report()}),
            );
        }
    }
    Ok(Value::Array(reports))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::order_check::tests::sample;
    #[test]
    fn wins_require_matched_positions_and_include_both_run_orders() {
        let mut rows = Vec::new();
        for case in order::vote_schedule() {
            let history = history::build([1; 16], case, true).unwrap();
            let mut row = sample(case, &history);
            if case.arm == BallotDraft {
                row.ack_ns -= 1;
            }
            rows.push(row);
        }
        let pairs = verify(&rows).unwrap();
        let combined = &pairs[2];
        assert_eq!(combined["all"]["ack_wins"], 12);
        assert_eq!(combined["all"]["drained_wins"], 0);
        assert_eq!(combined["control_first"]["count"], 7);
        assert_eq!(combined["candidate_first"]["count"], 5);
        rows[2].voters[1].ledger_growth += 1;
        assert!(verify(&rows).is_err());
        rows[2].voters[1].ledger_growth -= 1;
        rows[2].case.repeat = 8;
        assert!(verify(&rows).is_err());
    }
}
