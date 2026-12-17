//! Deterministic private inputs: two staged groups, one unrelated writer, exact checks.

use qoredb::{
    Receipt,
    handoff::branches::{Action, Delivery, Edit, Request, Select, Write},
    quorum::{Answer, Batch, Command, Leader, Mode, Network, Read, Transaction, Verdict},
};
use qoredb_reference::{checked, view};

pub const ACTOR: u32 = 0;
pub const BRANCH: u32 = 0;

/// Installed by the ordinary ordered path before any group is staged.
pub const BASE: u64 = 4;
/// One unrelated writer commits between private staging and the ordered turn.
pub const UNRELATED: u64 = 5;
/// Fresh positions claimed by group A then group B, in the supplied order.
pub const ORDERED: usize = 7;
pub const TIP: u64 = UNRELATED + ORDERED as u64;

const BASE_ROWS: [(u8, i64, &str); 4] = [
    (3, 100, "base-three"),
    (4, 110, "base-four"),
    (5, 120, "base-five"),
    (9, 130, "base-nine"),
];
const UNRELATED_TEXT: &str = "moved";

/// A: one ordinary write, one accepted insert, a read of the earlier insert, a guard.
pub const VERDICTS: [Verdict; ORDERED] = [
    Verdict::Committed,
    Verdict::Committed,
    Verdict::Conflict,
    Verdict::Exists,
    Verdict::Conflict,
    Verdict::Committed,
    Verdict::ReadOnly,
];
pub const EVENTS: [u16; ORDERED] = [1, 1, 0, 0, 0, 1, 0];

pub fn base<N: Network>(leader: &mut Leader<N>) -> Result<Vec<Transaction>, String> {
    let mut group = Vec::new();
    for (i, (key, time, text)) in BASE_ROWS.iter().enumerate() {
        let mut t = checked(leader.begin(ACTOR, BRANCH, i as u64 + 1))?;
        checked(t.put(*key, *time, text))?;
        group.push(t);
    }
    let batch = checked(leader.certify(Mode::Ordered, &group))?;
    if batch.reused != vec![false; group.len()]
        || batch
            .outcomes
            .iter()
            .any(|o| o.verdict != Verdict::Committed)
    {
        return Err(format!(
            "the base group did not decide as expected: {batch:?}"
        ));
    }
    Ok(group)
}

/// Both groups read at the same private cut; they are staged before ordering.
pub fn groups<N: Network>(
    leader: &Leader<N>,
) -> Result<(Vec<Transaction>, Vec<Transaction>), String> {
    let mut a = Vec::new();
    let mut t = checked(leader.begin(ACTOR, BRANCH, 101))?;
    checked(t.put(1, 200, "alpha"))?;
    a.push(t);
    let mut t = checked(leader.begin(ACTOR, BRANCH, 102))?;
    checked(t.insert(2, 210, "beta"))?;
    a.push(t);
    let mut t = checked(leader.begin(ACTOR, BRANCH, 103))?;
    checked(leader.point(&mut t, 2, Select::Latest))?;
    a.push(t);
    let mut t = checked(leader.begin(ACTOR, BRANCH, 104))?;
    checked(t.insert(4, 220, "beta-four"))?;
    a.push(t);
    let mut b = Vec::new();
    let mut t = checked(leader.begin(ACTOR, BRANCH, 105))?;
    checked(leader.point(&mut t, 5, Select::Latest))?;
    b.push(t);
    let mut t = checked(leader.begin(ACTOR, BRANCH, 106))?;
    checked(t.put(6, 230, "gamma"))?;
    b.push(t);
    let mut t = checked(leader.begin(ACTOR, BRANCH, 108))?;
    checked(leader.point(&mut t, 3, Select::Latest))?;
    b.push(t);
    Ok((a, b))
}

/// A different caller changes the version read by request 105.
pub fn unrelated<N: Network>(leader: &mut Leader<N>) -> Result<Receipt, String> {
    let base = view(leader, ACTOR, BRANCH, None)?;
    let command = Command {
        actor: ACTOR,
        request: Request {
            id: 500,
            base,
            action: Action::Update(vec![Write {
                key: 5,
                time: 500,
                edit: Edit::Put(UNRELATED_TEXT.into()),
            }]),
        },
    };
    let receipt = checked(leader.commit(&command))?;
    if receipt.sequence != UNRELATED {
        return Err(format!(
            "the unrelated writer installed slot {} instead of {UNRELATED}",
            receipt.sequence
        ));
    }
    Ok(receipt)
}

pub fn single<N: Network>(leader: &Leader<N>, id: u64, key: u8) -> Result<Transaction, String> {
    let mut t = checked(leader.begin(ACTOR, BRANCH, id))?;
    checked(t.put(key, 700, &format!("single-{key}")))?;
    Ok(t)
}

/// Four fresh completed inputs at the current cut.
pub fn fresh<N: Network>(leader: &Leader<N>, first: u64) -> Result<Vec<Transaction>, String> {
    (10u8..14)
        .enumerate()
        .map(|(i, key)| {
            let mut t = checked(leader.begin(ACTOR, BRANCH, first + i as u64))?;
            checked(t.put(key, 900 + i as i64, &format!("fresh-{key}")))?;
            Ok(t)
        })
        .collect()
}

/// Two staged groups covering exactly the eight-position takeover bound.
pub fn bound<N: Network>(
    leader: &Leader<N>,
) -> Result<(Vec<Transaction>, Vec<Transaction>), String> {
    let mut first = Vec::new();
    for (i, key) in (20u8..24).enumerate() {
        let mut t = checked(leader.begin(ACTOR, BRANCH, 1 + i as u64))?;
        checked(t.put(key, 10 + i as i64, &format!("bound-{key}")))?;
        first.push(t);
    }
    let mut second = Vec::new();
    for (i, key) in (24u8..28).enumerate() {
        let mut t = checked(leader.begin(ACTOR, BRANCH, 5 + i as u64))?;
        checked(t.put(key, 20 + i as i64, &format!("bound-{key}")))?;
        second.push(t);
    }
    Ok((first, second))
}

/// One expected committed feed position: slot, request id, written documents.
pub type Expected = Vec<(u64, u64, Vec<(u8, i64, String)>)>;

fn row(key: u8, time: i64, text: &str) -> Vec<(u8, i64, String)> {
    vec![(key, time, text.to_string())]
}

pub fn committed_staged() -> Expected {
    BASE_ROWS
        .iter()
        .enumerate()
        .map(|(i, (key, time, text))| (i as u64 + 1, i as u64 + 1, row(*key, *time, text)))
        .collect()
}

pub fn committed_ordered() -> Expected {
    let mut expected = committed_staged();
    expected.push((UNRELATED, 500, row(5, 500, UNRELATED_TEXT)));
    expected.push((6, 101, row(1, 200, "alpha")));
    expected.push((7, 102, row(2, 210, "beta")));
    expected.push((11, 106, row(6, 230, "gamma")));
    expected
}

pub fn check_batch(batch: &Batch, head: u64) -> Result<(), String> {
    if batch.reused != vec![false; ORDERED] {
        return Err(format!("a fresh order reused {batch:?}"));
    }
    if batch.outcomes.len() != ORDERED {
        return Err(format!(
            "the ordered group returned {} outcomes instead of {ORDERED}",
            batch.outcomes.len()
        ));
    }
    for (i, decision) in batch.outcomes.iter().enumerate() {
        if decision.verdict != VERDICTS[i]
            || decision.receipt.sequence != UNRELATED + 1 + i as u64
            || decision.receipt.events != EVENTS[i]
            || decision.receipt.sequence > head
        {
            return Err(format!(
                "ordered outcome {i} is {decision:?}, expected {:?} in slots {}..={}",
                VERDICTS[i],
                UNRELATED + 1,
                head
            ));
        }
    }
    Ok(())
}

/// Every committed position this caller may see, across every page.
pub fn feed<N: Network>(leader: &Leader<N>) -> Result<Vec<Delivery>, String> {
    let v = view(leader, ACTOR, BRANCH, None)?;
    let mut cursor = None;
    let mut items = Vec::new();
    loop {
        let Answer::Feed(page) =
            checked(leader.read(ACTOR, Read::Feed(v.clone(), cursor.take(), 32)))?
        else {
            return Err("the feed returned another answer".into());
        };
        items.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    Ok(items)
}

/// Every committed position appears exactly once, in the supplied group order.
pub fn check_feed<N: Network>(
    leader: &Leader<N>,
    head: u64,
    expected: &Expected,
) -> Result<(), String> {
    if leader.head().slot != head {
        return Err(format!(
            "the head is at slot {} instead of {head}",
            leader.head().slot
        ));
    }
    let items = feed(leader)?;
    if items.len() != expected.len() {
        return Err(format!(
            "the feed exposed {} committed positions instead of {}: {items:?}",
            items.len(),
            expected.len()
        ));
    }
    for (delivery, (position, request, writes)) in items.iter().zip(expected) {
        let got: Vec<(u8, i64, String)> = delivery
            .changes
            .iter()
            .map(|d| (d.key, d.time, d.edit.text().unwrap_or("<none>").to_string()))
            .collect();
        if delivery.position != *position || delivery.request != *request || got != *writes {
            return Err(format!(
                "delivery {delivery:?} is not position {position} request {request} writing {writes:?}"
            ));
        }
    }
    Ok(())
}

type Seen = Option<(u64, i64, String)>;

pub fn point<N: Network>(leader: &Leader<N>, key: u8) -> Result<Seen, String> {
    let v = view(leader, ACTOR, BRANCH, None)?;
    let Answer::Point(point) = checked(leader.read(ACTOR, Read::Point(v, key, Select::Latest)))?
    else {
        return Err("a point read returned another answer".into());
    };
    if point.key != key || point.select != Select::Latest {
        return Err("a point read changed its request".into());
    }
    Ok(point
        .document
        .map(|d: qoredb::handoff::branches::Document| {
            (
                d.id.transaction,
                d.time,
                d.edit.text().unwrap_or("<none>").to_string(),
            )
        }))
}

fn expect_point<N: Network>(leader: &Leader<N>, key: u8, want: Seen) -> Result<(), String> {
    let seen = point(leader, key)?;
    if seen != want {
        return Err(format!("key {key} shows {seen:?}, expected {want:?}"));
    }
    Ok(())
}

/// Private staging is invisible: the head and every watched key are unchanged.
pub fn check_staged_view<N: Network>(leader: &Leader<N>) -> Result<(), String> {
    if leader.head().slot != BASE {
        return Err(format!(
            "private staging moved the head to {}",
            leader.head().slot
        ));
    }
    for (key, want) in [
        (1, None),
        (2, None),
        (6, None),
        (8, None),
        (3, Some((1, 100, "base-three".to_string()))),
        (4, Some((2, 110, "base-four".to_string()))),
        (5, Some((3, 120, "base-five".to_string()))),
        (9, Some((4, 130, "base-nine".to_string()))),
    ] {
        expect_point(leader, key, want)?;
    }
    Ok(())
}

/// The recovered cut holds every ordered choice once, at its accepted position.
pub fn check_ordered_view<N: Network>(leader: &Leader<N>) -> Result<(), String> {
    if leader.head().slot != TIP {
        return Err(format!(
            "the recovered head is at slot {} instead of {TIP}",
            leader.head().slot
        ));
    }
    for (key, want) in [
        (1, Some((6, 200, "alpha".to_string()))),
        (2, Some((7, 210, "beta".to_string()))),
        (3, Some((1, 100, "base-three".to_string()))),
        (4, Some((2, 110, "base-four".to_string()))),
        (5, Some((UNRELATED, 500, UNRELATED_TEXT.to_string()))),
        (6, Some((11, 230, "gamma".to_string()))),
        (8, None),
        (9, Some((4, 130, "base-nine".to_string()))),
    ] {
        expect_point(leader, key, want)?;
    }
    Ok(())
}

/// A follow-up group proves the recovered cut still serves and duplicates nothing.
pub fn check_fresh<N: Network>(leader: &mut Leader<N>, first: u64) -> Result<(), String> {
    let group = fresh(leader, first)?;
    let head = leader.head().slot;
    let batch = checked(leader.certify(Mode::Ordered, &group))?;
    if batch
        .outcomes
        .iter()
        .any(|o| o.verdict != Verdict::Committed)
    {
        return Err(format!("a follow-up group did not commit: {batch:?}"));
    }
    if leader.head().slot != head + group.len() as u64 {
        return Err("a follow-up group did not take one position each".into());
    }
    for (i, key) in (10u8..14).enumerate() {
        let want = Some((head + 1 + i as u64, 900 + i as i64, format!("fresh-{key}")));
        expect_point(leader, key, want)?;
    }
    Ok(())
}

/// Private request ids must never reach the feed after a staged-only crash.
pub fn absent_ids<N: Network>(leader: &Leader<N>) -> Result<(), String> {
    for delivery in feed(leader)? {
        if (101..=108).contains(&delivery.request) {
            return Err(format!(
                "request {} of an unselected staged group reached the feed",
                delivery.request
            ));
        }
    }
    Ok(())
}
