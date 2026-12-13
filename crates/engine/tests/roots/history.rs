//! The three joint writes offset the conflict, read-only result and erasure.

#[path = "history/audit.rs"]
pub mod audit;
#[path = "history/model.rs"]
mod model;

pub use audit::audit;

use qoredb::roots::{Gap, Intent, Put};

/// Owner of the private fork; any other actor is refused.
pub const OWNER: u32 = 7;

/// Deterministic value text: exactly `useful` ASCII bytes.
pub fn value(key: u8, slot: u8, useful: usize) -> String {
    let mut text = format!("k{key:03} p{slot:03}");
    for _ in 0..red_tokens(key, slot) {
        text.push_str(" red");
    }
    for _ in 0..blue_tokens(key, slot) {
        text.push_str(" blue");
    }
    assert!(useful > text.len() + 1, "useful leaves no pad");
    let pad = useful - text.len() - 1;
    text.push(' ');
    text.push_str(&"x".repeat(pad));
    assert_eq!(text.len(), useful);
    text
}

fn red_tokens(key: u8, slot: u8) -> usize {
    match (key, slot) {
        (1, 1) => 3,
        (1, 10) => 2,
        (1, 6) => 1,
        (6, _) => 1,
        _ => 0,
    }
}

fn blue_tokens(key: u8, slot: u8) -> usize {
    if key == 5 || (key, slot) == (1, 5) {
        2
    } else {
        0
    }
}

pub fn intents(domain: &str, width: u8, useful: usize) -> Vec<Intent> {
    assert!(matches!(width, 8 | 32), "width is 8 or 32");
    assert!(matches!(useful, 500 | 1000), "useful is 500 or 1000");
    (1..=width)
        .map(|slot| {
            let (gap, puts, erase) = shape(slot, width);
            Intent {
                domain: domain.to_string(),
                id: 100 + slot as u32,
                gap,
                puts: puts
                    .into_iter()
                    .map(|(key, time)| Put {
                        key,
                        time,
                        value: value(key, slot, useful),
                    })
                    .collect(),
                erase,
            }
        })
        .collect()
}

fn gap(start: u8, end: u8) -> Gap {
    Gap {
        start,
        end,
        checked_to: end,
    }
}

fn shape(slot: u8, width: u8) -> (Option<Gap>, Vec<(u8, i64)>, Option<u8>) {
    match slot {
        1 => (None, vec![(1, 30), (129, 30)], None),
        2 => (Some(gap(10, 12)), vec![(10, 2)], None),
        3 => (Some(gap(10, 12)), vec![(11, 3)], None),
        4 => (Some(gap(5, 6)), vec![], None),
        5 => (None, vec![(1, 30), (140, 30)], None),
        6 => (None, vec![(1, 5), (141, 5)], None),
        7 => (None, vec![(7, 1)], None),
        slot if slot == width => (None, vec![], Some(7)),
        8 => (None, vec![(6, 8)], None),
        9 => (None, vec![(5, 9)], None),
        10 => (None, vec![(1, 10)], None),
        11 => (None, vec![(129, 11)], None),
        30 => (None, vec![(240, 30)], None),
        31 => (None, vec![(241, 31)], None),
        other => (None, vec![(40 + (other - 12), other as i64)], None),
    }
}
