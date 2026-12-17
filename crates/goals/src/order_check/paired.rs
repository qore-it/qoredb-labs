//! Hold the entire input history and installation bill fixed in each comparison.
use super::*;
use Arm::{Ballot, BallotDraft, Carry, Delta, DirectDraft, Full, Probe};

#[derive(Default)]
struct Counts {
    pairs: usize,
    order: usize,
    application: usize,
    ack: usize,
    drain: usize,
}

impl Counts {
    fn include(&mut self, a: &Sample, b: &Sample, application: bool) {
        self.pairs += 1;
        self.application += usize::from(application);
        self.order += usize::from(b.ack_ns - b.ordering_ns < a.ack_ns - a.ordering_ns);
        self.ack += usize::from(b.ack_ns - b.start_ns < a.ack_ns - a.start_ns);
        self.drain += usize::from(b.drained_ns - b.start_ns < a.drained_ns - a.start_ns);
    }

    fn report(&self, measured: bool) -> Value {
        let mut value = json!({"count":self.pairs,"order_wins":self.order,"ack_wins":self.ack,"drained_wins":self.drain});
        if measured {
            value["application_wins"] = json!(self.application);
        }
        value
    }
}

fn same(a: &Sample, b: &Sample) -> Result<()> {
    require(
        a.case.repeat == b.case.repeat
            && a.case.race == b.case.race
            && a.case.bytes == b.case.bytes
            && a.case.wide == b.case.wide
            && (a.case.arm.linked() != b.case.arm.linked() || a.head == b.head)
            && a.cuts == b.cuts
            && a.lagging_pages == b.lagging_pages
            && a.outcomes == b.outcomes
            && a.voters.iter().zip(&b.voters).all(|(l, r)| {
                let same_chain = a.case.arm.linked() == b.case.arm.linked();
                let same_layout = same_chain && a.case.arm.reference() == b.case.arm.reference();
                (!same_layout
                    || (l.ledger_bytes == r.ledger_bytes
                        && l.ledger_growth == r.ledger_growth
                        && l.frame_growth == r.frame_growth))
                    && (!same_chain || l.projection_growth == r.projection_growth)
            }),
        "paired inputs, history or stored frame bytes changed",
    )
}

pub(super) fn verify(
    samples: &[Sample],
    study: Study,
    applications: Option<&[u64]>,
) -> Result<Value> {
    let measured = study == Study::Cut;
    require(
        applications.map(<[u64]>::len) == measured.then_some(samples.len()),
        "missing paired activation",
    )?;
    let mut reports = vec![];
    let (width, contrasts): (usize, &[(Arm, Arm)]) = match study {
        Study::Vote => (
            4,
            &[
                (Carry, Ballot),
                (Carry, DirectDraft),
                (Carry, BallotDraft),
                (DirectDraft, BallotDraft),
                (Ballot, BallotDraft),
            ],
        ),
        Study::Incremental => (
            5,
            &[
                (DirectDraft, BallotDraft),
                (BallotDraft, Full),
                (Full, Probe),
                (Full, Delta),
                (Probe, Delta),
                (BallotDraft, Delta),
                (DirectDraft, Delta),
            ],
        ),
        Study::Cut => (
            5,
            &[
                (Delta, Arm::Inline),
                (Delta, Arm::InlineSeal),
                (Delta, Arm::ReferenceSeal),
                (Arm::Inline, Arm::InlineSeal),
                (Arm::Reference, Arm::ReferenceSeal),
                (Arm::Inline, Arm::Reference),
                (Arm::InlineSeal, Arm::ReferenceSeal),
            ],
        ),
        Study::Late => return Err(bad("not a vote study")),
    };
    let (_, cases, repetitions) = study.plan();
    require(
        samples.len() == cases.len() && samples.iter().map(|s| s.case).eq(cases.iter().copied()),
        "incomplete vote controls",
    )?;
    for case in cases.iter().filter(|c| c.repeat == 0).step_by(width) {
        let (bytes, race, wide) = (case.bytes, case.race, case.wide);
        for &(baseline, candidate) in contrasts {
            let mut all = Counts::default();
            let mut before = Counts::default();
            let mut after = Counts::default();
            for (block, group) in samples.chunks_exact(width).enumerate().filter(|(_, g)| {
                g[0].case.bytes == bytes && g[0].case.race == race && g[0].case.wide == wide
            }) {
                let index = |arm| {
                    group
                        .iter()
                        .position(|s| s.case.arm == arm)
                        .ok_or_else(|| bad("missing paired arm"))
                };
                let (i, j) = (index(baseline)?, index(candidate)?);
                let (a, b) = (&group[i], &group[j]);
                same(a, b)?;
                let win = applications.is_some_and(|v| v[block * width + j] < v[block * width + i]);
                all.include(a, b, win);
                if i < j {
                    before.include(a, b, win)
                } else {
                    after.include(a, b, win)
                }
            }
            require(
                all.pairs == repetitions && before.pairs > 0 && after.pairs > 0,
                "unpaired order study",
            )?;
            let mut entry = json!({"payload_bytes":bytes,"intervening":race,"control":baseline,
                "candidate":candidate,"all":all.report(measured),"control_first":before.report(measured),
                "candidate_first":after.report(measured)});
            if matches!(study, Study::Incremental | Study::Cut) {
                entry["wide"] = json!(wide);
            }
            reports.push(entry);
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
            let history = history::build([1; 16], case, Study::Vote).unwrap();
            let mut row = sample(case, &history);
            if case.arm == BallotDraft {
                row.ack_ns -= 1;
            }
            rows.push(row);
        }
        let pairs = verify(&rows, Study::Vote, None).unwrap();
        let combined = &pairs[2];
        assert_eq!(combined["all"]["ack_wins"], 12);
        assert_eq!(combined["all"]["drained_wins"], 0);
        assert_eq!(combined["control_first"]["count"], 7);
        assert_eq!(combined["candidate_first"]["count"], 5);
        rows[2].voters[1].ledger_growth += 1;
        assert!(verify(&rows, Study::Vote, None).is_err());
        rows[2].voters[1].ledger_growth -= 1;
        rows[2].case.repeat = 8;
        assert!(verify(&rows, Study::Vote, None).is_err());
    }
}
