//! Deterministic generated fixture: 12 actions of three ordered attempts.
use super::model::{Intent, Put};

pub const ACTIONS: usize = 12;
pub const PIN: u32 = 6;
pub const PRIVATE_FIRST: u32 = 2;
pub const PRIVATE_BASE: u64 = 9_000;
pub const BASE_CUT: u32 = 36;

const TERMS: [&str; 8] = [
    "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta",
];

fn normal(id: u64) -> Intent {
    let offset = id - 1001;
    let key = (offset % 11) as u16 + 1;
    let text = format!(
        "{} {} {}",
        TERMS[(offset % 8) as usize],
        TERMS[((offset * 3) % 8) as usize],
        if id.is_multiple_of(2) {
            "alpha"
        } else {
            "beta"
        }
    );
    Intent {
        id,
        at: 100 + (offset as i64) * 7,
        puts: vec![Put {
            key,
            time: 100 + (offset as i64) * 7,
            value: (id as i64) * 3 + key as i64,
            text,
        }],
        empty: None,
        withdraw: None,
    }
}

fn base_action(index: usize) -> Vec<Intent> {
    let first = 1001 + (index as u64) * 3;
    (0..3).map(|n| normal(first + n)).collect()
}

pub fn cold(index: usize) -> Vec<Intent> {
    (0..3)
        .map(|offset| {
            let n = (3 * index + offset) as u64;
            let mut intent = normal(2001 + n);
            intent.at = n as i64 * 2;
            intent.puts[0].time = intent.at;
            intent
        })
        .collect()
}

/// The exact attempts persisted by action `index`.
pub fn action(index: usize) -> Vec<Intent> {
    assert!(index < ACTIONS, "action index");
    let mut intents = base_action(index);
    match index {
        1 => {
            let mut extra = normal(1040).puts.remove(0);
            extra.key = 12;
            intents[2].puts.push(extra);
        }
        3 => intents[1] = normal(1001),
        6 => {
            intents[0].at = 5;
            intents[0].puts[0].time = 5;
            intents[1] = normal(1005);
        }
        5 => {
            intents[1].empty = Some((10, 12));
            intents[1].puts[0].key = 5;
        }
        7 => {
            intents[1].puts.clear();
        }
        9 => {
            intents[2].puts.clear();
            intents[2].withdraw = Some(super::model::Withdraw {
                keys: vec![4, 7],
                terms: vec!["gamma".into()],
            });
        }
        10 => {
            intents[0].puts[0].key = 4;
        }
        _ => {}
    }
    intents
}

pub fn private_intent(index: usize) -> Intent {
    Intent {
        id: PRIVATE_BASE + index as u64,
        at: 1000 + index as i64,
        puts: vec![Put {
            key: 500 + index as u16,
            time: 1000 + index as i64,
            value: (index as i64) * 11,
            text: format!("private fork step {index}"),
        }],
        empty: None,
        withdraw: None,
    }
}

pub fn private_intents() -> Vec<Intent> {
    (PRIVATE_FIRST as usize..ACTIONS)
        .map(private_intent)
        .collect()
}

pub fn point_keys(_index: usize) -> Vec<u16> {
    vec![1, 4, 7, 11]
}

pub fn range_windows(_index: usize) -> Vec<(i64, i64)> {
    vec![(0, 120), (100, 400)]
}

pub fn search_terms(index: usize) -> Vec<Vec<&'static str>> {
    if index < 9 {
        vec![vec!["alpha"], vec!["beta", "delta"], vec!["gamma"]]
    } else {
        vec![vec!["delta"], vec!["alpha", "theta"]]
    }
}

/// Number of transactions intentionally left behind the tip.
pub fn feed_lag(index: usize) -> u32 {
    if index.is_multiple_of(4) { 2 } else { 0 }
}
