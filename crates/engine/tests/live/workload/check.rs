//! Read verification: every answer must equal the independent logical replay.

use super::{FEED, PAGE, Tally};
use crate::Client;
use crate::oracle::Oracle;
use qoredb::handoff::branches::{
    Cursor, Delivery, Document, Edit, Error, Hit, Page, Query, Select, View, Write,
};
use qoredb::quorum::{Answer, Failure, Read};

const WALKS: usize = 64;
const MODES: [Select; 4] = [
    Select::Latest,
    Select::Oldest,
    Select::Effective(5),
    Select::Effective(30),
];
const KEYS: [u8; 6] = [1, 2, 129, 130, 131, 140];

pub(super) fn view(c: &mut impl Client, branch: u32) -> View {
    let Answer::View(view) = answer(c, branch, Read::View(branch, None), "current view") else {
        panic!("view answered with the wrong variant")
    };
    assert_eq!(view.branch, branch);
    view
}

pub(super) fn relabel(c: &mut impl Client, view: &View) -> View {
    let Answer::View(fresh) = answer(
        c,
        view.branch,
        Read::View(view.branch, Some(view.cut.clone())),
        "relabel",
    ) else {
        panic!("view answered with the wrong variant")
    };
    assert_eq!(fresh.branch, view.branch);
    fresh
}

/// Every write of the step is visible once, at the step's own position.
pub(super) fn visible(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    view: &View,
    writes: &[Write],
    sequence: u64,
) {
    for write in writes {
        let doc =
            point(c, model, t, view, write.key, Select::Latest).expect("the write is visible");
        assert_eq!(doc.id.transaction, sequence);
    }
}

pub(super) fn page(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    view: &View,
    query: &Query,
    limit: usize,
) -> Vec<Hit> {
    let mut items = Vec::new();
    let mut cursor: Option<Cursor> = None;
    for _ in 0..WALKS {
        let Answer::Hits(page) = answer(
            c,
            view.branch,
            Read::Page(view.clone(), query.clone(), cursor.take(), limit),
            "page",
        ) else {
            panic!("page answered with the wrong variant")
        };
        assert_eq!(page.view, *view);
        assert_eq!(page.query.as_ref(), Some(query));
        assert!(page.items.len() <= limit);
        t.pages += 1;
        items.extend(page.items);
        cursor = page.next;
        if cursor.is_none() {
            break;
        }
    }
    assert!(cursor.is_none(), "page continuation must close");
    let want = model.page(view, query);
    assert_eq!(items, want, "{view:?} {query:?}");
    items
}

pub(super) fn point(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    view: &View,
    key: u8,
    select: Select,
) -> Option<Document> {
    let Answer::Point(point) = answer(
        c,
        view.branch,
        Read::Point(view.clone(), key, select),
        "point",
    ) else {
        panic!("point answered with the wrong variant")
    };
    assert_eq!(point.view, *view);
    assert_eq!((point.key, point.select), (key, select));
    assert_eq!(point.document, model.point(view, key, select));
    t.points += 1;
    if point.document.as_ref().is_some_and(redacted) {
        t.redactions += 1;
    }
    point.document
}

pub(super) fn feed(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    view: &View,
    limit: usize,
) -> Vec<Delivery> {
    let Answer::Feed(first) = answer(
        c,
        view.branch,
        Read::Feed(view.clone(), None, limit),
        "feed",
    ) else {
        panic!("feed answered with the wrong variant")
    };
    let first = count_page(t, first, view, limit);
    let mut items = first.items;
    let mut cursor = first.next;
    for _ in 0..WALKS {
        let Some(at) = cursor.take() else { break };
        let Answer::Feed(page) = answer(
            c,
            view.branch,
            Read::Feed(view.clone(), Some(at), limit),
            "feed",
        ) else {
            panic!("feed answered with the wrong variant")
        };
        let page = count_page(t, page, view, limit);
        items.extend(page.items);
        cursor = page.next;
    }
    assert!(cursor.is_none(), "feed continuation must close");
    assert_eq!(items, model.feed(view));
    items
}

/// Ordered delivery from a refreshed old cut, exactly after its pinned position.
pub(super) fn follow(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    previous: &View,
    next: &View,
    limit: usize,
) -> Vec<Delivery> {
    let Answer::Feed(first) = answer(
        c,
        next.branch,
        Read::Follow(previous.clone(), next.clone(), limit),
        "follow",
    ) else {
        panic!("follow answered with the wrong variant")
    };
    let first = count_page(t, first, next, limit);
    let mut items = first.items;
    let mut cursor = first.next;
    for _ in 0..WALKS {
        let Some(at) = cursor.take() else { break };
        let Answer::Feed(page) = answer(
            c,
            next.branch,
            Read::Feed(next.clone(), Some(at), limit),
            "follow",
        ) else {
            panic!("follow answered with the wrong variant")
        };
        let page = count_page(t, page, next, limit);
        items.extend(page.items);
        cursor = page.next;
    }
    assert!(cursor.is_none(), "follow continuation must close");
    let want: Vec<Delivery> = model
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

pub(super) fn refuse_stale(c: &mut impl Client, t: &mut Tally, actor: u32, read: Read) {
    match c.read(actor, read) {
        Err(Failure::Rejected(Error::Stale)) => t.refusals += 1,
        other => panic!("a stale cut must be refused, got {other:?}"),
    }
}

pub(super) fn whole(c: &mut impl Client, model: &Oracle, t: &mut Tally, view: &View) {
    for select in MODES {
        page(c, model, t, view, &query(select, None, 0, 255), PAGE);
    }
    page(
        c,
        model,
        t,
        view,
        &query(Select::Latest, Some("red"), 0, 255),
        PAGE,
    );
    page(
        c,
        model,
        t,
        view,
        &query(Select::All, Some("red"), 0, 255),
        FEED,
    );
    let seed = point(c, model, t, view, 2, Select::Oldest).expect("key 2 seed");
    page(
        c,
        model,
        t,
        view,
        &query(Select::Exact(seed.id), None, 0, 255),
        PAGE,
    );
    for select in MODES {
        for key in KEYS {
            point(c, model, t, view, key, select);
        }
    }
}

pub(super) fn old(c: &mut impl Client, model: &Oracle, t: &mut Tally, view: &View) {
    for select in MODES {
        page(c, model, t, view, &query(select, None, 0, 255), PAGE);
    }
    for key in KEYS {
        point(c, model, t, view, key, Select::Latest);
    }
}

pub(super) fn ranges(c: &mut impl Client, model: &Oracle, t: &mut Tally, view: &View) {
    for (start, end) in [(1u8, 5u8), (129, 145)] {
        page(
            c,
            model,
            t,
            view,
            &query(Select::Latest, None, start, end),
            1,
        );
    }
}

pub(super) fn redacted(document: &Document) -> bool {
    matches!(document.edit, Edit::Denied | Edit::Erased)
}

fn answer(c: &mut impl Client, actor: u32, read: Read, what: &str) -> Answer {
    c.read(actor, read)
        .unwrap_or_else(|failure| panic!("{what}: {failure:?}"))
}

fn query(select: Select, text: Option<&str>, start: u8, end: u8) -> Query {
    Query {
        select,
        start,
        end,
        text: text.map(str::to_string),
    }
}

fn count_page(t: &mut Tally, page: Page<Delivery>, view: &View, limit: usize) -> Page<Delivery> {
    assert_eq!(page.view, *view);
    assert!(page.query.is_none());
    assert!(page.items.len() <= limit);
    t.feed_pages += 1;
    t.deliveries += page.items.len() as u64;
    t.redactions += page
        .items
        .iter()
        .flat_map(|delivery| &delivery.changes)
        .filter(|change| redacted(change))
        .count() as u64;
    page
}
