//! Independent oracle and real-engine runner for bounded preorder histories.

use qoredb::{
    VersionId,
    handoff::branches::{Action, Delivery, Document, Edit, Request, Select, Write},
    quorum::{Answer, Command, Leader, Mode, Network, Read, Transaction, Verdict},
};
use qoredb_goals::synthesis::certification::{SPLITS, Shape, generate};
use qoredb_reference::{checked, local::Local, view};

pub const KEYS: [u8; 4] = [126, 127, 128, 129];

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Independent,
    Hot,
    Cross,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Independent => "independent",
            Self::Hot => "hot",
            Self::Cross => "cross",
        }
    }
}

fn code(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::Committed => 0,
        Verdict::Exists => 1,
        Verdict::Conflict => 2,
        Verdict::ReadOnly => 3,
        Verdict::Policy => 4,
    }
}

/// Split state arrays by key, each in ascending key order.
pub fn split_states(split: [u8; 2], states: [u8; 4]) -> ([u8; 2], [u8; 2]) {
    let mut left = Vec::with_capacity(2);
    let mut right = Vec::with_capacity(2);
    for (idx, state) in states.into_iter().enumerate() {
        if split.contains(&KEYS[idx]) {
            left.push(state);
        } else {
            right.push(state);
        }
    }
    assert_eq!((left.len(), right.len()), (2, 2));
    ([left[0], left[1]], [right[0], right[1]])
}

fn request_time(kind: Kind, tx: usize, variant: usize) -> i64 {
    match kind {
        Kind::Cross => 5,
        Kind::Independent | Kind::Hot => [1, 5, 6, 19][(tx + variant) % 4],
    }
}

fn request_write(kind: Kind, tx: usize, variant: usize) -> (usize, i64) {
    match kind {
        Kind::Independent => (tx, request_time(kind, tx, variant)),
        Kind::Hot => (0, request_time(kind, tx, variant)),
        Kind::Cross => match tx {
            0 => (0, 5),
            1 => (3, 5),
            2 => (1, 5),
            _ => (2, 5),
        },
    }
}

fn request_payload(kind: Kind, tx: usize, variant: usize) -> String {
    format!(
        "{}-request-{}-payload-v{variant}-body",
        kind.name(),
        101 + tx
    )
}

fn interloper_time(state: u8, variant: usize) -> i64 {
    match state {
        0 => 0,
        1 => {
            if variant.is_multiple_of(2) {
                1
            } else {
                5
            }
        }
        2 => {
            if variant.is_multiple_of(2) {
                6
            } else {
                19
            }
        }
        _ => unreachable!("invalid generated state"),
    }
}

fn interloper_payload(idx: usize, state: u8) -> String {
    format!("interloper-key-{}-state-{}-value", KEYS[idx], state)
}

pub fn interloper_writes(states: [u8; 4], variant: usize) -> Vec<Write> {
    states
        .into_iter()
        .enumerate()
        .filter(|&(_, state)| state != 0)
        .map(|(idx, state)| Write {
            key: KEYS[idx],
            time: interloper_time(state, variant),
            edit: Edit::Put(interloper_payload(idx, state)),
        })
        .collect()
}

/// Independent verdict oracle for the bounded shapes and time classes.
pub fn expected_codes(kind: Kind, states: [u8; 4], order: [u8; 4]) -> [u8; 4] {
    let mut keys = states;
    let mut out = [3u8; 4];
    for (pos, &tx) in order.iter().enumerate() {
        let t = usize::from(tx);
        let (conflict, insert, key) = match kind {
            Kind::Independent => (false, true, t),
            Kind::Hot => (false, true, 0),
            Kind::Cross => match t {
                0 => (keys[1] == 1 || keys[2] == 1, true, 0),
                1 => (keys[0] != 0, true, 3),
                2 => (keys[3] != 0, false, 1),
                _ => (keys[1] != 0, false, 2),
            },
        };
        out[pos] = if conflict {
            2
        } else if insert && keys[key] != 0 {
            1
        } else {
            keys[key] = 1;
            0
        };
    }
    out
}

fn expected_feed(kind: Kind, states: [u8; 4], variant: usize, order: [u8; 4]) -> Vec<Delivery> {
    let mut latest: [Option<VersionId>; 4] = [None; 4];
    let mut out = vec![];
    let writes = interloper_writes(states, variant);
    let head_before = if writes.is_empty() {
        0
    } else {
        let mut docs = vec![];
        for (ordinal, write) in writes.iter().enumerate() {
            let idx = usize::from(write.key) - usize::from(KEYS[0]);
            let id = VersionId {
                transaction: 1,
                ordinal: ordinal as u16,
            };
            let previous = latest[idx];
            latest[idx] = Some(id);
            docs.push(Document {
                key: write.key,
                id,
                previous,
                time: write.time,
                edit: write.edit.clone(),
            });
        }
        out.push(Delivery {
            branch: 0,
            position: 1,
            request: 100,
            changes: docs,
        });
        1u64
    };
    let codes = expected_codes(kind, states, order);
    for (offset, &tx) in order.iter().enumerate() {
        if codes[offset] != 0 {
            continue;
        }
        let t = usize::from(tx);
        let position = head_before + 1 + offset as u64;
        let (idx, time) = request_write(kind, t, variant);
        let id = VersionId {
            transaction: position,
            ordinal: 0,
        };
        let previous = latest[idx];
        latest[idx] = Some(id);
        out.push(Delivery {
            branch: 0,
            position,
            request: 101 + t as u64,
            changes: vec![Document {
                key: KEYS[idx],
                id,
                previous,
                time,
                edit: Edit::Put(request_payload(kind, t, variant)),
            }],
        });
    }
    out
}

fn build_request(
    local: &mut Local,
    kind: Kind,
    tx: usize,
    variant: usize,
) -> Result<Transaction, String> {
    let payload = request_payload(kind, tx, variant);
    let leader = local.service_mut();
    let mut ticket = checked(leader.begin(0, 0, 101 + tx as u64))?;
    match kind {
        Kind::Independent | Kind::Hot => {
            let (idx, time) = request_write(kind, tx, variant);
            checked(ticket.insert(KEYS[idx], time, &payload))?;
        }
        Kind::Cross => match tx {
            0 => {
                let span = checked(leader.range(&mut ticket, 127, 129, Select::Effective(5)))?;
                if !span.items.is_empty() {
                    return Err("Cross A observed a nonempty genesis range".into());
                }
                checked(ticket.insert(126, 5, &payload))?;
            }
            1 => {
                let point = checked(leader.point(&mut ticket, 126, Select::Latest))?;
                if point.document.is_some() {
                    return Err("Cross B observed a genesis point".into());
                }
                checked(ticket.insert(129, 5, &payload))?;
            }
            2 => {
                let point = checked(leader.point(&mut ticket, 129, Select::Latest))?;
                if point.document.is_some() {
                    return Err("Cross C observed a genesis point".into());
                }
                checked(ticket.put(127, 5, &payload))?;
            }
            _ => {
                let point = checked(leader.point(&mut ticket, 127, Select::Latest))?;
                if point.document.is_some() {
                    return Err("Cross D observed a genesis point".into());
                }
                checked(ticket.put(128, 5, &payload))?;
            }
        },
    }
    Ok(ticket)
}

fn feed<N: Network>(leader: &Leader<N>) -> Result<Vec<Delivery>, String> {
    let current = view(leader, 0, 0, None)?;
    let mut cursor = None;
    let mut items = vec![];
    let mut pages = 0;
    loop {
        let Answer::Feed(page) =
            checked(leader.read(0, Read::Feed(current.clone(), cursor.take(), 3)))?
        else {
            return Err("feed returned another answer".into());
        };
        if page.view != current || page.items.len() > 3 {
            return Err("feed page changed view or limit".into());
        }
        pages += 1;
        if pages > 8 {
            return Err("feed did not terminate".into());
        }
        items.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => return Ok(items),
        }
    }
}

fn from_readers(
    local: &Local,
    kind: Kind,
    order: [u8; 4],
    expected: [u8; 4],
) -> Result<(), String> {
    let shape = match kind {
        Kind::Independent => Shape::Independent,
        Kind::Hot => Shape::Hot,
        Kind::Cross => Shape::Cross,
    };
    let leader = local.service();
    let cut = view(leader, 0, 0, None)?;
    let exists = |key, selector| {
        let Answer::Point(p) = checked(leader.read(0, Read::Point(cut.clone(), key, selector)))?
        else {
            return Err("missing observation".to_string());
        };
        if p.view != cut || p.key != key || p.select != selector {
            return Err("mismatched pinned observation".into());
        }
        Ok(p.document.is_some())
    };
    let mut observed = [0; 4];
    for (key, s) in KEYS.into_iter().zip(&mut observed) {
        *s = match (
            exists(key, Select::Latest)?,
            exists(key, Select::Effective(5))?,
        ) {
            (false, false) => 0,
            (true, true) => 1,
            (true, false) => 2,
            (false, true) => return Err("impossible occupied prefix".into()),
        };
    }
    for split in SPLITS {
        let machine = generate(shape, split).map_err(|e| e.to_string())?;
        let (x, y) = split_states(split, observed);
        let a = machine.left(x).ok_or("invalid left state")?;
        let b = machine.right(y).ok_or("invalid right state")?;
        if machine.resolve(a, b, order) != Some(expected) {
            return Err(format!("mismatched live state {observed:?} on {split:?}"));
        }
    }
    Ok(())
}

pub fn run_case(
    kind: Kind,
    states: [u8; 4],
    order: [u8; 4],
    variant: usize,
    loss: Option<u8>,
    predicted: [u8; 4],
) -> Result<(), String> {
    let independent = expected_codes(kind, states, order);
    if independent != predicted {
        return Err(format!(
            "{} states {states:?} order {order:?} v{variant}: protocol {predicted:?} != independent {independent:?}",
            kind.name()
        ));
    }
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let db = root.path().join("db");
    let mut local = Local::create(&db, [10, 20, 30])?;
    let mut requests = Vec::with_capacity(4);
    for tx in 0..4 {
        requests.push(build_request(&mut local, kind, tx, variant)?);
    }
    let writes = interloper_writes(states, variant);
    let head_before = if writes.is_empty() {
        0
    } else {
        let base = view(local.service(), 0, 0, None)?;
        let command = Command {
            actor: 0,
            request: Request {
                id: 100,
                base,
                action: Action::Update(writes.clone()),
            },
        };
        let receipt = checked(local.service_mut().commit(&command))?;
        if receipt.sequence != 1 || receipt.events != writes.len() as u16 {
            return Err(format!("unexpected interloper receipt {receipt:?}"));
        }
        1u64
    };
    let unavailable = match loss {
        Some(mask) => {
            if ![1u8, 2, 4].contains(&mask) {
                return Err(format!("invalid single-voter loss mask {mask}"));
            }
            let before = local.traffic()?.unavailable;
            local.isolate(mask)?;
            Some(before)
        }
        None => None,
    };
    from_readers(&local, kind, order, predicted)?;
    let before_certification = local.traffic()?.unavailable;
    let serial: Vec<Transaction> = order
        .iter()
        .map(|&tx| requests[usize::from(tx)].clone())
        .collect();
    let batch = checked(local.service_mut().certify(Mode::Ordered, &serial))?;
    if let Some(before) = unavailable
        && (before_certification <= before || local.traffic()?.unavailable <= before_certification)
    {
        return Err("isolated member not exercised during observation and certification".into());
    }
    if batch.outcomes.len() != 4 || batch.reused.iter().any(|&r| r) {
        return Err(format!("unexpected fresh batch shape {batch:?}"));
    }
    for (offset, decision) in batch.outcomes.iter().enumerate() {
        let actual = code(decision.verdict);
        if actual != predicted[offset] {
            return Err(format!(
                "{} states {states:?} order {order:?} v{variant} slot{}: actual {actual} ({:?}) != predicted {}",
                kind.name(),
                order[offset],
                decision.verdict,
                predicted[offset]
            ));
        }
        let want_position = head_before + 1 + offset as u64;
        if decision.receipt.sequence != want_position {
            return Err(format!(
                "{} order {order:?}: position {} != {want_position}",
                kind.name(),
                decision.receipt.sequence
            ));
        }
        let want_events = if decision.verdict == Verdict::Committed {
            1
        } else {
            0
        };
        if decision.receipt.events != want_events {
            return Err(format!(
                "{} order {order:?}: events {} != {want_events}",
                kind.name(),
                decision.receipt.events
            ));
        }
    }
    let head_after = head_before + 4;
    if local.head().slot != head_after {
        return Err(format!(
            "{} head {} != {head_after}",
            kind.name(),
            local.head().slot
        ));
    }
    let want_feed = expected_feed(kind, states, variant, order);
    let got_feed = feed(local.service())?;
    if got_feed != want_feed {
        return Err(format!(
            "{} states {states:?} order {order:?} v{variant}: feed {got_feed:?} != {want_feed:?}",
            kind.name()
        ));
    }
    let config = local.config();
    let saved_outcomes = batch.outcomes.clone();
    drop(local);

    let mut reopened = Local::open(&db, config, 2)?;
    if reopened.head().slot != head_after {
        return Err(format!(
            "{} reopen head {} != {head_after}",
            kind.name(),
            reopened.head().slot
        ));
    }
    let retry = checked(reopened.service_mut().certify(Mode::Ordered, &serial))?;
    if retry.reused != vec![true; 4] || retry.outcomes.as_slice() != saved_outcomes.as_slice() {
        return Err(format!(
            "{} order {order:?}: retry after reopen changed: {retry:?} vs {saved_outcomes:?}",
            kind.name()
        ));
    }
    let mut reversed = serial.clone();
    reversed.reverse();
    let reverse_retry = checked(reopened.service_mut().certify(Mode::Ordered, &reversed))?;
    if reverse_retry.reused != vec![true; 4]
        || !reverse_retry
            .outcomes
            .iter()
            .rev()
            .eq(saved_outcomes.iter())
    {
        return Err(format!(
            "{} order {order:?}: reversed retry changed outcomes",
            kind.name()
        ));
    }
    if reopened.head().slot != head_after {
        return Err(format!("{} retry moved head after reopen", kind.name()));
    }
    let reopened_feed = feed(reopened.service())?;
    if reopened_feed != want_feed {
        return Err(format!(
            "{} order {order:?}: reopened feed changed: {reopened_feed:?} != {want_feed:?}",
            kind.name()
        ));
    }
    Ok(())
}
