//! Post-promotion checks with the donor offline.
//!
//! Exact retries must return the published decisions without a new position, a
//! changed retry must be refused, the old raw view label must be stale, every
//! pin must agree with the oracle under the current erasure, and one fresh
//! sibling decision must reach its subscriber.

use super::model::{at, text, view, write};
use super::{Checks, Workload};
use qoredb::handoff::branches::{Edit, Error, Select};
use qoredb::quorum::{Failure, Leader, Mode, Network, Read, Verdict};

impl Workload {
    /// Run after the replacement is promoted and the donor is offline.
    pub fn finish<N: Network>(&mut self, l: &mut Leader<N>) -> Checks {
        assert!(self.fork_cut.is_some(), "fork before finish");
        assert!(self.raw.is_some(), "erase before finish");
        assert_eq!(
            l.head().policy,
            self.policy,
            "erasure revision survived promotion"
        );

        // Every closed group, newest first: same requests, same decisions, no
        // new position. The recorded receipts make the replay exact.
        for index in (0..self.groups.len()).rev() {
            let (mode, requests, outcomes) = {
                let group = &self.groups[index];
                (
                    group.mode,
                    group.requests.clone(),
                    group.batch.outcomes.clone(),
                )
            };
            let head = l.head().clone();
            let retried = l
                .certify(mode, &requests)
                .unwrap_or_else(|error| panic!("retry of group {index}: {error:?}"));
            assert_eq!(
                retried.outcomes, outcomes,
                "retry of group {index} changed a decision"
            );
            assert!(
                retried.reused.iter().all(|reused| *reused),
                "retry of group {index} published again"
            );
            assert_eq!(l.head(), &head, "retry of group {index} moved the head");
            self.retried += 1;
            self.synced(l);
        }
        assert_eq!(
            self.retried,
            self.groups.len() as u64,
            "every closed group was retried"
        );

        // The same request id with a different action is a mismatch.
        let mut changed = self.groups[0].requests[0].clone();
        changed
            .put(150, 90, "changed")
            .expect("changed retry write");
        let refusal = l
            .certify(Mode::Ordered, &[changed])
            .expect_err("a changed retry must be refused");
        assert_eq!(refusal, Failure::Rejected(Error::Mismatch), "changed retry");
        self.refusals.push(refusal);
        self.synced(l);

        // Subscriber, ranked, temporal, branch and erasure parity on the
        // current pin and on every fork pin.
        let before = self.inspect(l);
        assert!(before.views > 1, "audited views");
        assert!(before.points > 0, "audited points");
        assert!(before.deliveries > 0, "audited deliveries");

        // The pre-erasure raw view label carries an old revision.
        let raw = self.raw.clone().expect("erase before finish");
        for key in [7u8, 1] {
            let stale = l
                .read(0, Read::Point(raw.clone(), key, Select::Latest))
                .expect_err("an old raw view must be refused");
            assert_eq!(
                stale,
                Failure::Rejected(Error::Stale),
                "old raw view of {key}"
            );
            self.refusals.push(stale);
        }

        // Private divergence: the fork pin holds only the first change, still
        // carries the current erasure, and never reaches past `first`.
        let fork = at(l, 1, self.fork_cut.expect("fork before finish"));
        assert_eq!(
            text(self.point(l, &fork, 1, Select::Latest)),
            "red",
            "fork pin"
        );
        assert_eq!(
            self.point(l, &fork, 7, Select::Latest).map(|doc| doc.edit),
            Some(Edit::Erased),
            "old pin keeps the current erasure"
        );
        let (bounded, _) = self.deliveries(l, &fork);
        assert!(
            bounded
                .iter()
                .all(|delivery| delivery.position <= self.first_cut),
            "the fork pin stops at the first change"
        );
        assert_eq!(
            bounded.len() as u64,
            self.first_cut,
            "the fork pin serves every published position up to the first change"
        );
        assert!(
            bounded.iter().all(|delivery| delivery.branch == 0),
            "no private branch 1 change is published before the fork"
        );
        let tip = view(l, 0);
        assert_eq!(
            text(self.point(l, &tip, 1, Select::Latest)),
            "red",
            "latest"
        );
        assert_eq!(
            text(self.point(l, &tip, 1, Select::Effective(30))),
            "blue",
            "effective tie at 30"
        );
        assert_eq!(
            text(self.point(l, &tip, 1, Select::Oldest)),
            "original",
            "oldest version"
        );
        assert_eq!(
            self.point(l, &tip, 7, Select::Latest).map(|doc| doc.edit),
            Some(Edit::Erased),
            "current erasure fence"
        );

        // One further fresh decision on the sibling, then its subscriber.
        let base = l.head().slot;
        let mut sibling = l.begin(1, 1, 901).expect("sibling decision begins");
        sibling.put(41, 70, "sibling red").expect("sibling write");
        let requests = vec![sibling];
        let writes = vec![vec![write(41, 70, "sibling red")]];
        let batch = l
            .certify(Mode::Ordered, &requests)
            .unwrap_or_else(|error| panic!("sibling close: {error:?}"));
        assert_eq!(l.head().slot, base + 1, "one sibling position");
        assert_eq!(batch.outcomes[0].verdict, Verdict::Committed, "sibling");
        self.record(1, base, &requests, &writes, &batch);
        self.synced(l);
        let pin = view(l, 1);
        assert_eq!(pin.cut.through, base + 1, "sibling tip");
        let (feed, _) = self.deliveries(l, &pin);
        assert_eq!(feed, self.model.feed(&pin), "sibling feed");
        let last = feed.last().expect("sibling feed is not empty");
        assert_eq!(last.request, 901, "subscriber sees the sibling decision");
        assert_eq!(last.position, base + 1);
        assert_eq!(
            last.changes.first().map(|doc| doc.key),
            Some(41),
            "sibling change"
        );
        let (other, _) = self.deliveries(l, &view(l, 0));
        assert!(
            other.iter().all(|delivery| delivery.request != 901),
            "the sibling decision stays private"
        );
        self.inspect(l)
    }
}
