//! Regenerate the exact independent and reference lengths for a v18 history.
use super::{ENVELOPE, ROWS};
use crate::bench_server::{frame_inventory::encoding, protocol::StoreId};

pub(crate) const ENTITY: &str = "/packingplan/a";
const PREFIX: &str = "qzbplan ";
const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn suffix(mut state: u64, n: usize) -> String {
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            char::from(ALPHABET[(state % 62) as usize])
        })
        .collect()
}

pub(crate) fn texts() -> [String; 6] {
    let fresh = |seed: u64| {
        format!(
            "{PREFIX}{}",
            suffix(
                seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
                3600 - PREFIX.len()
            )
        )
    };
    let edit = |base: &str, n: usize| {
        format!(
            "{}{}",
            &base[..base.len() - n],
            suffix(0x5eed_1234_9abc_def1, n)
        )
    };
    let first = fresh(0x51);
    let second = edit(&first, 16);
    let third = edit(&second, 120);
    [first, second, third, fresh(0x52), fresh(0x53), fresh(0x54)]
}

pub(super) struct Lengths {
    pub compact: [u64; ROWS],
    pub dense: [u64; ROWS],
    pub delta: [u64; ROWS - 1],
}

pub(super) fn lengths(store: [u8; 16]) -> std::io::Result<Lengths> {
    let texts = texts();
    let bodies: [_; ROWS] = std::array::from_fn(|i| {
        let n = i as u64 + 1;
        encoding::body(
            StoreId(store),
            n,
            &format!("packingplan/{n}"),
            ENTITY,
            Some(700 + n as i64),
            (i > 0).then_some(n - 1),
            &texts[i],
        )
    });
    let compact = bodies.each_ref().map(|b| ENVELOPE + b.len() as u64);
    let mut dense = [0; ROWS];
    let mut delta = [0; ROWS - 1];
    for (i, body) in bodies.iter().enumerate() {
        dense[i] = ENVELOPE + zstd::bulk::compress(body, 3)?.len() as u64;
        if i > 0 {
            delta[i - 1] = ENVELOPE + 40 + encoding::delta(&bodies[i - 1], body)?.len() as u64;
        }
    }
    Ok(Lengths {
        compact,
        dense,
        delta,
    })
}
