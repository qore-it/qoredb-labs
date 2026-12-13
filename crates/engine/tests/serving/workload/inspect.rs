//! Parity of every stored intermediate cut with the independent oracle.
//!
//! Each audit resolves an old pin through `Read::At`, which applies the
//! current authorization, then checks points, ranked text, bounded `All`
//! history and the ordered feed against the model. Nothing here publishes, so
//! it is valid both before and after the serving copy is flushed or reopened.

use super::Workload;
use super::model::{at, view};
use qoredb::VersionId;
use qoredb::handoff::branches::{Delivery, Document, Hit, Query, Select, View};
use qoredb::quorum::{Answer, Leader, Network, Read};
use serde::Serialize;

/// What one audit pass proved. `through` lists the branch 0 positions checked;
/// `first` is the view at the group's first position, relative `+2`.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Checks {
    pub views: u64,
    pub points: u64,
    pub pages: u64,
    pub feeds: u64,
    pub deliveries: u64,
    pub through: Vec<u64>,
    pub first: View,
}

impl Workload {
    /// Version id of `t3`'s `blue` at time 30: the third example decision.
    fn blue(&self) -> VersionId {
        VersionId {
            transaction: self.first_cut + 2,
            ordinal: 0,
        }
    }

    /// Read-only pass. Called on the unflushed suffix, after flush and reopen,
    /// and after the fork and erasure.
    pub fn inspect<N: Network>(&self, l: &Leader<N>) -> Checks {
        self.synced(l);
        let mut checks = Checks {
            views: 0,
            points: 0,
            pages: 0,
            feeds: 0,
            deliveries: 0,
            through: Vec::new(),
            first: self.cut(l, 0, self.first_cut),
        };
        let mut last = (0usize, 0usize);
        for (index, &through) in self.cuts.iter().enumerate() {
            if index == 0 {
                assert_eq!(
                    through, self.first_cut,
                    "the first stored cut is relative +2"
                );
            } else {
                assert!(
                    through > self.cuts[index - 1],
                    "stored cuts ascend at {through}"
                );
            }
            let view = self.cut(l, 0, through);
            checks.views += 1;
            checks.through.push(through);
            let counts = self.audit(l, &view, &mut checks);
            assert!(counts.0 >= last.0, "feed shrinks at {through}");
            assert!(counts.1 >= last.1, "history shrinks at {through}");
            last = counts;
        }
        for &through in &self.fork_cuts {
            let view = self.cut(l, 1, through);
            assert_eq!(view.cut.through, through, "fork pin exact at {through}");
            checks.views += 1;
            self.audit(l, &view, &mut checks);
        }
        let tip = view(l, 0);
        if self.cuts.last() != Some(&tip.cut.through) {
            assert!(
                self.cuts.last().is_none_or(|cut| *cut < tip.cut.through),
                "current cut precedes the stored cuts"
            );
            assert_eq!(tip.policy, l.head().policy, "current policy at the tip");
            checks.views += 1;
            checks.through.push(tip.cut.through);
            let counts = self.audit(l, &tip, &mut checks);
            assert!(counts.0 >= last.0, "feed shrinks at the tip");
            assert!(counts.1 >= last.1, "history shrinks at the tip");
        }
        checks
    }

    /// The old pin of `branch` at `through`, with the current policy.
    fn cut<N: Network>(&self, l: &Leader<N>, branch: u32, through: u64) -> View {
        let view = at(l, branch, through);
        assert_eq!(view.branch, branch, "cut branch at {branch}@{through}");
        assert_eq!(
            view.cut.through, through,
            "old pin exact at {branch}@{through}"
        );
        assert_eq!(
            view.policy,
            l.head().policy,
            "current policy at {branch}@{through}"
        );
        view
    }

    /// Points, ranked text, bounded history and the ordered feed for one view.
    fn audit<N: Network>(&self, l: &Leader<N>, view: &View, checks: &mut Checks) -> (usize, usize) {
        let probes = [
            (1u8, Select::Latest),
            (1, Select::Effective(5)),
            (1, Select::Effective(30)),
            (1, Select::Oldest),
            (1, Select::Exact(self.blue())),
            (129, Select::Latest),
            (129, Select::Effective(30)),
            (7, Select::Latest),
        ];
        for (key, select) in probes {
            let Answer::Point(point) = l
                .read(view.branch, Read::Point(view.clone(), key, select))
                .unwrap_or_else(|error| panic!("point {key} at {}: {error:?}", view.cut.through))
            else {
                panic!("point answer for {key} at {}", view.cut.through)
            };
            assert_eq!(
                point.view, *view,
                "point view {key} at {}",
                view.cut.through
            );
            assert_eq!(point.key, key);
            assert_eq!(point.select, select);
            assert_eq!(
                point.document,
                self.model.point(view, key, select),
                "point {key} {select:?} at {} branch {}",
                view.cut.through,
                view.branch
            );
            checks.points += 1;
        }
        let ranked = Query {
            select: Select::Latest,
            start: 1,
            end: 255,
            text: Some("red".into()),
        };
        let (hits, reads) = self.paginate(l, view, &ranked);
        checks.pages += reads;
        assert_eq!(
            hits,
            self.model.page(view, &ranked),
            "ranked red at {} branch {}",
            view.cut.through,
            view.branch
        );
        let history = Query {
            select: Select::All,
            start: 1,
            end: 255,
            text: None,
        };
        let (entries, reads) = self.paginate(l, view, &history);
        checks.pages += reads;
        assert_eq!(
            entries,
            self.model.page(view, &history),
            "history at {} branch {}",
            view.cut.through,
            view.branch
        );
        let (feed, reads) = self.deliveries(l, view);
        checks.feeds += reads;
        checks.deliveries += feed.len() as u64;
        assert_eq!(
            feed,
            self.model.feed(view),
            "feed at {} branch {}",
            view.cut.through,
            view.branch
        );
        assert!(
            feed.windows(2)
                .all(|pair| pair[0].position <= pair[1].position),
            "feed order at {}",
            view.cut.through
        );
        (feed.len(), entries.len())
    }

    /// One point answer compared with the oracle before it is returned.
    pub(super) fn point<N: Network>(
        &self,
        l: &Leader<N>,
        view: &View,
        key: u8,
        select: Select,
    ) -> Option<Document> {
        let Answer::Point(point) = l
            .read(view.branch, Read::Point(view.clone(), key, select))
            .unwrap_or_else(|error| panic!("point {key} at {}: {error:?}", view.cut.through))
        else {
            panic!("point answer for {key} at {}", view.cut.through)
        };
        assert_eq!(
            point.view, *view,
            "point view {key} at {}",
            view.cut.through
        );
        assert_eq!(
            point.document,
            self.model.point(view, key, select),
            "point {key} {select:?} at {} branch {}",
            view.cut.through,
            view.branch
        );
        point.document
    }

    fn paginate<N: Network>(&self, l: &Leader<N>, view: &View, query: &Query) -> (Vec<Hit>, u64) {
        let mut items = Vec::new();
        let mut next = None;
        let mut reads = 0u64;
        loop {
            let Answer::Hits(page) = l
                .read(
                    view.branch,
                    Read::Page(view.clone(), query.clone(), next, 8),
                )
                .unwrap_or_else(|error| panic!("page at {}: {error:?}", view.cut.through))
            else {
                panic!("page answer at {}", view.cut.through)
            };
            assert_eq!(page.view, *view);
            reads += 1;
            assert!(reads < 512, "pagination terminated at {}", view.cut.through);
            items.extend(page.items);
            next = page.next;
            if next.is_none() {
                break;
            }
        }
        (items, reads)
    }

    pub(super) fn deliveries<N: Network>(
        &self,
        l: &Leader<N>,
        view: &View,
    ) -> (Vec<Delivery>, u64) {
        let mut items = Vec::new();
        let mut next = None;
        let mut reads = 0u64;
        loop {
            let Answer::Feed(page) = l
                .read(view.branch, Read::Feed(view.clone(), next, 8))
                .unwrap_or_else(|error| panic!("feed at {}: {error:?}", view.cut.through))
            else {
                panic!("feed answer at {}", view.cut.through)
            };
            assert_eq!(page.view, *view);
            reads += 1;
            assert!(reads < 512, "feed terminated at {}", view.cut.through);
            items.extend(page.items);
            next = page.next;
            if next.is_none() {
                break;
            }
        }
        (items, reads)
    }
}
