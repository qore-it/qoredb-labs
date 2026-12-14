//! Deterministic fresh cohort: seven four-write transactions and one read-only.
use crate::Result;
use qoredb::{
    Receipt, StoreId,
    handoff::branches::{Select, View},
    quorum::{Batch, Leader, Network, Transaction, Verdict},
};
use qoredb_reference::checked;

/// Positions are the prefix slot plus one; receipts must land on 9..=16.
pub const FIRST: u64 = 9;
pub const IDS: [u64; 8] = [
    9_100_100, 9_100_101, 9_100_102, 9_100_103, 9_100_104, 9_100_105, 9_100_106, 9_100_107,
];
pub const VERDICTS: [Verdict; 8] = [
    Verdict::Committed,
    Verdict::ReadOnly,
    Verdict::Committed,
    Verdict::Committed,
    Verdict::Conflict,
    Verdict::Committed,
    Verdict::Committed,
    Verdict::Exists,
];
pub const EVENTS: [u16; 8] = [4, 0, 4, 4, 0, 4, 4, 0];

pub struct Built {
    pub txs: Vec<Transaction>,
    pub base: View,
    pub content: String,
}

pub fn selected(choice: u8) -> Result<&'static str> {
    match choice {
        0 => Ok("red span selection four"),
        1 => Ok("blue span selection five"),
        _ => Err("caller choice must be 0 or 1".into()),
    }
}

fn payload(tag: &str, key: u8) -> String {
    format!("span fault {tag} key {key} 0123456789abcdef0123456789abcdef0123456789abcdef")
}

/// The committed value of the fourth four-write transaction, key 13.
pub fn four(key: u8) -> String {
    payload("four", key)
}

fn chosen_text(choice: u8, altered: bool) -> Result<&'static str> {
    Ok(if altered {
        "altered span selection"
    } else {
        selected(choice)?
    })
}

fn writes(t: &mut Transaction, tag: &str, rows: &[(u8, i64)]) -> Result<()> {
    for &(key, time) in rows {
        checked(t.put(key, time, &payload(tag, key)))?;
    }
    Ok(())
}

/// Build the same authoritative records from any closed prefix at slot eight.
pub fn build<N: Network>(leader: &Leader<N>, choice: u8, altered: bool) -> Result<Built> {
    let chosen = chosen_text(choice, altered)?;
    let mut txs = Vec::with_capacity(8);
    let mut bases = Vec::with_capacity(8);
    let mut next = |tx: Transaction| {
        bases.push(tx.view().clone());
        txs.push(tx);
    };
    let mut t = checked(leader.begin(0, 0, IDS[0]))?;
    writes(&mut t, "one", &[(1, 101), (9, 102), (17, 103), (25, 104)])?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[1]))?;
    checked(leader.point(&mut t, 0, Select::Latest))?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[2]))?;
    writes(&mut t, "two", &[(2, 201), (10, 202), (18, 203), (26, 204)])?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[3]))?;
    writes(&mut t, "four", &[(3, 301), (11, 302), (13, 303), (27, 304)])?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[4]))?;
    checked(leader.point(&mut t, 13, Select::Latest))?;
    writes(&mut t, "five", &[(4, 401), (12, 402), (20, 403), (28, 404)])?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[5]))?;
    checked(t.put(5, 501, chosen))?;
    writes(&mut t, "six", &[(15, 502), (23, 503), (31, 504)])?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[6]))?;
    writes(
        &mut t,
        "seven",
        &[(6, 601), (16, 602), (24, 603), (32, 604)],
    )?;
    next(t);
    let mut t = checked(leader.begin(0, 0, IDS[7]))?;
    writes(&mut t, "eight", &[(7, 701), (8, 702), (30, 703)])?;
    checked(t.insert(1, 705, &payload("eight", 1)))?;
    next(t);
    let base = bases.first().ok_or("empty cohort")?.clone();
    if base.branch != 0 || base.cut.through != 8 || bases.iter().any(|b| *b != base) {
        return Err("cohort does not share the authorized cut".into());
    }
    Ok(Built {
        txs,
        base,
        content: chosen.into(),
    })
}

pub fn expected(choice: u8) -> Result<Vec<(u8, Option<String>)>> {
    let chosen = selected(choice)?.to_string();
    Ok(vec![
        (0, Some("blue current".into())),
        (1, Some(payload("one", 1))),
        (3, Some(four(3))),
        (4, Some("red orchard".into())),
        (5, Some(chosen)),
        (7, None),
        (8, Some("blue berry".into())),
        (9, Some(payload("one", 9))),
        (12, Some("lime green".into())),
        (13, Some(four(13))),
        (20, None),
        (28, None),
        (30, None),
        (33, None),
    ])
}

pub fn deliveries() -> Vec<(u64, u16)> {
    let mut out = vec![];
    for (i, verdict) in VERDICTS.iter().enumerate() {
        if *verdict == Verdict::Committed {
            out.push((FIRST + i as u64, EVENTS[i]));
        }
    }
    out
}

pub fn receipt(domain: StoreId, index: usize) -> Receipt {
    Receipt {
        store_id: domain,
        sequence: FIRST + index as u64,
        events: EVENTS[index],
    }
}

pub fn expect_batch(batch: &Batch, first: usize, domain: StoreId) -> Result<()> {
    if !matches!((first, batch.outcomes.len()), (0, 4 | 8) | (4, 4))
        || batch.reused.len() != batch.outcomes.len()
    {
        return Err("recovered decision has the wrong width".into());
    }
    for (offset, decision) in batch.outcomes.iter().enumerate() {
        let index = first + offset;
        if decision.verdict != VERDICTS[index] || decision.receipt != receipt(domain, index) {
            return Err(format!(
                "recovered decision {index} differs: {:?}",
                decision.receipt
            ));
        }
    }
    Ok(())
}
