//! Majority answers checked against the independent logical replay.

use qoredb::handoff::branches::{
    self, Cursor, Delivery, Document, Edit, Hit, Page, Query, Select as S, View,
};
use qoredb::quorum::{Answer, Failure, Read};
use serde::Serialize;

use super::cluster::Cluster;
use super::oracle::Oracle;

const WALKS: usize = 64;
const MODES: [S; 4] = [S::Latest, S::Oldest, S::Effective(5), S::Effective(30)];
const KEYS: [u8; 6] = [1, 2, 129, 130, 131, 140];

#[derive(Default, Clone, Copy, Debug, Serialize)]
pub struct Counts {
    pub views: u64,
    pub points: u64,
    pub pages: u64,
    pub feed_pages: u64,
    pub deliveries: u64,
    pub redactions: u64,
    pub refusals: u64,
}

fn query(select: S, text: Option<&str>, start: u8, end: u8) -> Query {
    Query {
        select,
        start,
        end,
        text: text.map(str::to_string),
    }
}

fn redacted(document: &Document) -> bool {
    matches!(document.edit, Edit::Denied | Edit::Erased)
}

struct Audit<'a> {
    cluster: &'a mut Cluster,
    oracle: &'a Oracle,
    counts: Counts,
}

impl<'a> Audit<'a> {
    fn reply(&mut self, actor: u32, read: Read, what: &str) -> Answer {
        self.cluster
            .read(actor, read)
            .unwrap_or_else(|failure| panic!("{what}: {failure:?}"))
    }

    fn refuse(&mut self, actor: u32, read: Read, want: branches::Error) {
        match self.cluster.read(actor, read) {
            Err(Failure::Rejected(error)) if error == want => self.counts.refusals += 1,
            other => panic!("expected {want:?}, got {other:?}"),
        }
    }

    fn page(&mut self, view: &View, query: &Query, limit: usize) -> Vec<Hit> {
        let mut cursor: Option<Cursor> = None;
        let mut items = Vec::new();
        for _ in 0..WALKS {
            let page = self.first(view, query, cursor.take(), limit);
            assert_eq!(page.query.as_ref(), Some(query));
            items.extend(page.items);
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        assert!(cursor.is_none(), "page continuation did not close");
        assert_eq!(items, self.oracle.page(view, query));
        items
    }

    fn first(&mut self, v: &View, q: &Query, at: Option<Cursor>, limit: usize) -> Page<Hit> {
        let Answer::Hits(page) = self.reply(
            v.branch,
            Read::Page(v.clone(), q.clone(), at, limit),
            "page",
        ) else {
            panic!("page answered with the wrong variant");
        };
        assert_eq!(page.view, *v);
        assert!(page.items.len() <= limit);
        self.counts.pages += 1;
        page
    }

    fn point(&mut self, v: &View, key: u8, select: S) -> Option<Document> {
        let Answer::Point(point) =
            self.reply(v.branch, Read::Point(v.clone(), key, select), "point")
        else {
            panic!("point answered with the wrong variant");
        };
        assert_eq!(point.view, *v);
        assert_eq!((point.key, point.select), (key, select));
        assert_eq!(point.document, self.oracle.point(v, key, select));
        self.counts.points += 1;
        if point.document.as_ref().is_some_and(redacted) {
            self.counts.redactions += 1;
        }
        point.document
    }

    fn redactions(&mut self, deliveries: &[Delivery]) {
        self.counts.redactions += deliveries
            .iter()
            .flat_map(|delivery| &delivery.changes)
            .filter(|change| redacted(change))
            .count() as u64;
    }

    fn count_page(&mut self, page: Page<Delivery>, view: &View, limit: usize) -> Page<Delivery> {
        assert_eq!(page.view, *view);
        assert!(page.query.is_none());
        assert!(page.items.len() <= limit);
        self.counts.feed_pages += 1;
        self.counts.deliveries += page.items.len() as u64;
        self.redactions(&page.items);
        page
    }

    fn feed_page(&mut self, view: &View, cursor: Option<Cursor>, limit: usize) -> Page<Delivery> {
        let Answer::Feed(page) =
            self.reply(view.branch, Read::Feed(view.clone(), cursor, limit), "feed")
        else {
            panic!("feed answered with the wrong variant");
        };
        self.count_page(page, view, limit)
    }

    fn drain(&mut self, view: &View, first: Page<Delivery>, limit: usize) -> Vec<Delivery> {
        let mut items = first.items;
        let mut cursor = first.next;
        for _ in 0..WALKS {
            let Some(from) = cursor.take() else { break };
            let page = self.feed_page(view, Some(from), limit);
            items.extend(page.items);
            cursor = page.next;
        }
        assert!(cursor.is_none(), "feed continuation did not close");
        items
    }

    fn feed(&mut self, view: &View, limit: usize) -> Vec<Delivery> {
        let first = self.feed_page(view, None, limit);
        let items = self.drain(view, first, limit);
        assert_eq!(items, self.oracle.feed(view));
        items
    }

    fn follow(&mut self, previous: &View, next: &View, limit: usize) -> Vec<Delivery> {
        let Answer::Feed(page) = self.reply(
            next.branch,
            Read::Follow(previous.clone(), next.clone(), limit),
            "follow",
        ) else {
            panic!("follow answered with the wrong variant");
        };
        let first = self.count_page(page, next, limit);
        let items = self.drain(next, first, limit);
        let want: Vec<Delivery> = self
            .oracle
            .feed(next)
            .into_iter()
            .filter(|delivery| delivery.position > previous.cut.through)
            .collect();
        assert_eq!(
            items, want,
            "follow must resume exactly after the pinned cut"
        );
        items
    }

    fn whole(&mut self, view: &View) {
        for select in MODES {
            self.page(view, &query(select, None, 0, 255), 4);
        }
        self.page(view, &query(S::Latest, Some("red"), 0, 255), 4);
        self.page(view, &query(S::All, Some("red"), 0, 255), 8);
        let seed = self.point(view, 2, S::Oldest).expect("key 2 seed");
        self.page(view, &query(S::Exact(seed.id), None, 0, 255), 4);
        for select in MODES {
            for key in KEYS {
                self.point(view, key, select);
            }
        }
    }

    fn old(&mut self, view: &View) {
        for select in MODES {
            self.page(view, &query(select, None, 0, 255), 4);
        }
        for key in KEYS {
            self.point(view, key, S::Latest);
        }
    }

    fn ranges(&mut self, view: &View) {
        for (start, end) in [(1u8, 5u8), (129, 145)] {
            self.page(view, &query(S::Latest, None, start, end), 1);
        }
    }

    fn relabel(&mut self, view: &View) -> View {
        let Answer::View(relabel) = self.reply(
            view.branch,
            Read::View(view.branch, Some(view.cut.clone())),
            "relabel",
        ) else {
            panic!("view answered with the wrong variant");
        };
        self.counts.views += 1;
        relabel
    }

    fn latest(&mut self, view: &View, key: u8) -> Document {
        self.point(view, key, S::Latest)
            .unwrap_or_else(|| panic!("key {key} must exist"))
    }
}

pub(super) fn check(
    cluster: &mut Cluster,
    oracle: &Oracle,
    reversed: &View,
    sibling: &View,
) -> Counts {
    let mut audit = Audit {
        cluster,
        oracle,
        counts: Counts::default(),
    };
    let mut current = Vec::new();
    for branch in 0..3u32 {
        let Answer::View(view) = audit.reply(branch, Read::View(branch, None), "current view")
        else {
            panic!("view answered with the wrong variant");
        };
        assert_eq!(view.branch, branch);
        audit.counts.views += 1;
        current.push(view);
    }
    assert!(
        reversed.policy < current[1].policy,
        "reversed pin precedes policy"
    );
    assert!(
        sibling.policy < current[2].policy,
        "sibling pin precedes policy"
    );

    for view in &current {
        audit.whole(view);
    }
    audit.ranges(&current[0]);
    audit.ranges(&current[1]);
    let five = audit
        .point(&current[1], 2, S::Effective(5))
        .expect("time five");
    assert_eq!(five.time, 5, "time 5 correction must win");
    let thirty = audit
        .point(&current[1], 2, S::Effective(30))
        .expect("time thirty");
    assert_eq!(thirty.time, 30);
    assert!(audit.point(&current[1], 2, S::Effective(0)).is_none());

    let parent = audit.feed(&current[0], 16);
    audit.feed(&current[1], 8);
    audit.feed(&current[2], 8);
    for (key, want) in [(129, Edit::Erased), (130, Edit::Denied)] {
        let change = parent
            .iter()
            .flat_map(|delivery| &delivery.changes)
            .find(|change| change.key == key)
            .expect("delivered key");
        assert_eq!(change.edit, want);
    }
    assert_eq!(audit.latest(&current[0], 129).edit, Edit::Erased);
    assert_eq!(audit.latest(&current[0], 130).edit, Edit::Denied);
    assert_eq!(audit.latest(&current[0], 1).edit.text(), Some("blue"));
    let cold = audit.point(&current[0], 222, S::Latest);
    assert!(
        cold.is_none_or(|d| !matches!(d.edit, Edit::Put(_))),
        "cold tail not live"
    );

    for view in [reversed, sibling] {
        for read in [
            Read::Page(view.clone(), query(S::Latest, Some("red"), 0, 255), None, 2),
            Read::Point(view.clone(), 1, S::Latest),
            Read::Feed(view.clone(), None, 8),
        ] {
            audit.refuse(view.branch, read, branches::Error::Stale);
        }
    }

    let old1 = audit.relabel(reversed);
    assert_eq!(old1.branch, 1);
    assert_eq!(old1.cut, reversed.cut);
    assert_eq!(old1.policy, current[1].policy);
    let old2 = audit.relabel(sibling);
    assert_eq!(old2.branch, 2);
    assert_eq!(old2.cut, sibling.cut);
    assert_eq!(old2.policy, current[2].policy);

    audit.old(&old1);
    let rank = audit.page(&old1, &query(S::Latest, Some("red"), 0, 255), 4);
    assert_eq!(
        rank.iter().map(|hit| hit.doc.key).collect::<Vec<_>>(),
        vec![2, 1],
        "the nonmatching insert reverses rank"
    );
    audit.feed(&old1, 8);
    audit.old(&old2);
    assert!(
        matches!(audit.latest(&old2, 1).edit, Edit::Delete(_)),
        "key 1 private delete"
    );
    audit.feed(&old2, 8);
    audit.follow(&old1, &current[1], 8);
    audit.follow(&old2, &current[2], 8);

    for view in &current {
        let actor = (view.branch + 1) % 3;
        audit.refuse(
            actor,
            Read::View(view.branch, None),
            branches::Error::Forbidden,
        );
        audit.refuse(
            actor,
            Read::Page(view.clone(), query(S::Latest, Some("red"), 0, 255), None, 2),
            branches::Error::Forbidden,
        );
    }

    let wide = query(S::Latest, None, 1, 200);
    let probe = audit.first(&current[1], &wide, None, 1);
    let cursor = probe.next.expect("a whole latest range continues");
    audit.refuse(
        2,
        Read::Page(current[2].clone(), wide, Some(cursor), 1),
        branches::Error::Stale,
    );

    audit.counts
}
