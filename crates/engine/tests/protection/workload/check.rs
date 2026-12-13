//! Read verification, commit plumbing and bounded pagination.

use super::{Tally, WALKS};
use crate::Client;
use crate::oracle::Oracle;
use qoredb::Receipt;
use qoredb::handoff::branches::{
    Action, Cursor, Delivery, Document, Edit, Error, Hit, Page, Query, Request, Select, View, Write,
};
use qoredb::quorum::{Answer, Command, Failure, Read};

pub(super) fn accept(
    c: &mut impl Client,
    model: &mut Oracle,
    id: u64,
    base: View,
    action: Action,
) -> Receipt {
    let command = Command {
        actor: base.branch,
        request: Request { id, base, action },
    };
    let receipt = c
        .commit(&command)
        .unwrap_or_else(|failure| panic!("seed commit {id}: {failure:?}"));
    assert_eq!(
        receipt.sequence,
        model.through() + 1,
        "seed commit {id} must extend the head"
    );
    assert_eq!(receipt.events, events(&command.request.action));
    model.accept(receipt.sequence, &command.request);
    receipt
}

pub(super) fn bytes(command: &Command) -> u64 {
    serde_json::to_vec(command).unwrap().len() as u64 + 4
}

pub(super) fn put(key: u8, time: i64, value: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(value.into()),
    }
}

pub(super) fn delete(key: u8, time: i64) -> Write {
    Write {
        key,
        time,
        edit: Edit::Delete("private".into()),
    }
}

pub(super) fn update(writes: Vec<Write>) -> Action {
    Action::Update(writes)
}

pub(super) fn events(action: &Action) -> u16 {
    match action {
        Action::Update(writes) => u16::try_from(writes.len()).unwrap(),
        _ => 0,
    }
}

pub(super) fn writes_of(action: &Action) -> &[Write] {
    match action {
        Action::Update(writes) => writes,
        _ => &[],
    }
}

pub(super) fn view(c: &mut impl Client, branch: u32) -> View {
    let Answer::View(view) = answer(c, branch, Read::View(branch, None), "view") else {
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
    assert_eq!(items, model.page(view, query), "{view:?} {query:?}");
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

/// One bounded feed page: enough to carry the seed deliveries it inspects.
pub(super) fn feed_head(
    c: &mut impl Client,
    model: &Oracle,
    t: &mut Tally,
    view: &View,
    limit: usize,
) -> Vec<Delivery> {
    let Answer::Feed(page) = answer(
        c,
        view.branch,
        Read::Feed(view.clone(), None, limit),
        "feed",
    ) else {
        panic!("feed answered with the wrong variant")
    };
    let page = count_page(t, page, view, limit);
    let want = model.feed(view);
    assert_eq!(page.items, want[..page.items.len()], "{view:?}");
    page.items
}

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
    assert_eq!(items, want, "follow must resume after the pinned cut");
    items
}

pub(super) fn refuse_stale(c: &mut impl Client, t: &mut Tally, actor: u32, read: Read) {
    match c.read(actor, read) {
        Err(Failure::Rejected(Error::Stale)) => t.refusals += 1,
        other => panic!("a stale cut must be refused, got {other:?}"),
    }
}

pub(super) fn redacted(document: &Document) -> bool {
    matches!(document.edit, Edit::Denied | Edit::Erased)
}

pub(super) fn answer(c: &mut impl Client, actor: u32, read: Read, what: &str) -> Answer {
    c.read(actor, read)
        .unwrap_or_else(|failure| panic!("{what}: {failure:?}"))
}

pub(super) fn count_page(
    t: &mut Tally,
    page: Page<Delivery>,
    view: &View,
    limit: usize,
) -> Page<Delivery> {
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
