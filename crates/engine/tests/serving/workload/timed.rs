//! Four positions: write, invalidated observation, write and read-only.

use super::model::{at, text, view, write};
use super::{Keys, Step, Workload};
use qoredb::handoff::branches::Select;
use qoredb::quorum::{Answer, Failure, Leader, Mode, Network, Read, Verdict};
use std::time::Instant;

impl Workload {
    /// Close one ordered group at `ordinal`, or return an error without
    /// publishing anything (the driver retries after separate maintenance).
    pub fn timed<N: Network>(
        &mut self,
        l: &mut Leader<N>,
        ordinal: u64,
        hot: bool,
    ) -> Result<Step, Failure> {
        let keys = Keys::new(ordinal, hot);
        let low = format!("low {ordinal}");
        let high = format!("high {ordinal}");
        let conflict = format!("conflict {ordinal}");
        let red = if hot {
            format!("red hot {ordinal}")
        } else {
            format!("red spread {ordinal}")
        };
        let base = view(l, 0);
        assert_eq!(
            base.cut.through,
            l.head().slot,
            "group {ordinal} starts at the head"
        );
        let id = |slot: u64| 1000 + ordinal * 10 + slot;
        let mut a = l.begin(0, 0, id(0))?;
        a.put(keys.low, 60, &low)?;
        a.put(keys.high, 60, &high)?;
        let mut b = l.begin(0, 0, id(1))?;
        let observed = l.point(&mut b, keys.low, Select::Latest)?;
        assert_eq!(observed.view, base, "fresh read view of {}", id(1));
        assert_eq!(
            observed.document,
            self.model.point(&base, keys.low, Select::Latest),
            "fresh read of {} at {}",
            id(1),
            base.cut.through
        );
        let mut points = 1;
        b.put(keys.low, 61, &conflict)?;
        let mut c = l.begin(0, 0, id(2))?;
        c.put(keys.target, 62, &red)?;
        let mut d = l.begin(0, 0, id(3))?;
        let untouched = l.point(&mut d, keys.unaffected, Select::Latest)?;
        assert_eq!(untouched.view, base);
        assert_eq!(
            untouched.document,
            self.model.point(&base, keys.unaffected, Select::Latest),
            "fresh read of {} at {}",
            id(3),
            base.cut.through
        );
        points += 1;
        let requests = vec![a, b, c, d];
        let writes = vec![
            vec![write(keys.low, 60, &low), write(keys.high, 60, &high)],
            vec![write(keys.low, 61, &conflict)],
            vec![write(keys.target, 62, &red)],
            Vec::new(),
        ];
        let start = Instant::now();
        let batch = match l.certify(Mode::Ordered, &requests) {
            Ok(batch) => batch,
            Err(error) => {
                assert_eq!(
                    l.head().slot,
                    base.cut.through,
                    "failed close {ordinal} published after {error:?}"
                );
                return Err(error);
            }
        };
        let ack = Instant::now();
        assert_eq!(
            l.head().slot,
            base.cut.through + 4,
            "group {ordinal} positions"
        );
        let verdicts: Vec<_> = batch.outcomes.iter().map(|d| d.verdict).collect();
        assert_eq!(
            verdicts,
            [
                Verdict::Committed,
                Verdict::Conflict,
                Verdict::Committed,
                Verdict::ReadOnly
            ],
            "group {ordinal} hot {hot}"
        );
        self.record(0, base.cut.through, &requests, &writes, &batch);
        self.synced(l);
        let mut views = 0;
        for offset in [1u64, 2] {
            let through = base.cut.through + offset;
            let view = at(l, 0, through);
            assert_eq!(view.cut.through, through);
            assert_eq!(view.policy, l.head().policy);
            views += 1;
            let Answer::Point(point) = l
                .read(0, Read::Point(view.clone(), keys.low, Select::Latest))
                .unwrap_or_else(|error| panic!("intermediate low at {through}: {error:?}"))
            else {
                panic!("intermediate low answer at {through}")
            };
            assert_eq!(
                point.document,
                self.model.point(&view, keys.low, Select::Latest),
                "intermediate low at {through} of group {ordinal}"
            );
            points += 1;
            if offset == 2 {
                assert_eq!(
                    text(self.model.point(&view, keys.low, Select::Latest)),
                    low,
                    "the aborted put must not publish in group {ordinal}"
                );
            }
        }
        Ok(Step {
            start,
            ack,
            batch,
            points,
            views,
            ordinal,
            hot,
            mode: Mode::Ordered,
            base: base.cut.through,
            first: base.cut.through + 1,
            through: base.cut.through + 4,
            ids: [id(0), id(1), id(2), id(3)],
            keys,
        })
    }
}
