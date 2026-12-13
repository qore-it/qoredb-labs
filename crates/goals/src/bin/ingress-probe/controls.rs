//! Negative controls, kept outside every timed frame.
//!
//! Each control rebuilds a malformed or stale artifact and requires a real
//! predicate to reject it.

use crate::predicates::{central_compare, resident_check};
use crate::record::{Control, Lane, check_lane, fold, hex, piece_bytes, stripe_bytes};
use qoredb_goals::ingress::{BODY_BYTES, Leaf, Scope, Summary, body, root, stripe};

pub const KINDS: [&str; 12] = [
    "stale_epoch",
    "foreign_object",
    "wrong_width",
    "missing_piece",
    "seam_tamper",
    "out_of_order_join",
    "duplicate_piece",
    "early_piece",
    "owner_substitution",
    "single_owner",
    "wrong_range",
    "oversized_piece",
];
pub const CONTROL_GENERATION: u64 = 1;
const WIDTH: usize = 8;

pub fn evaluate() -> Result<Vec<Control>, String> {
    let mut controls = Vec::with_capacity(KINDS.len());
    for kind in KINDS {
        if !evaluate_kind(kind)? {
            return Err(format!("control {kind} was not rejected"));
        }
        controls.push(Control {
            name: kind.into(),
            kind: kind.into(),
            generation: CONTROL_GENERATION,
            rejected: true,
        });
    }
    Ok(controls)
}

/// Return whether the malformed artifact was rejected by its real predicate.
pub fn evaluate_kind(kind: &str) -> Result<bool, String> {
    let generation = CONTROL_GENERATION;
    let scope = Scope {
        object: 1,
        generation,
    };
    let data = body(generation);
    let good = root(scope, &data, WIDTH).map_err(|message| message.to_string())?;
    let width = stripe_bytes(WIDTH) as usize;
    let rejected = match kind {
        "stale_epoch" => {
            let stale = root(
                Scope {
                    object: 1,
                    generation: generation + 1,
                },
                &data,
                WIDTH,
            )
            .map_err(|message| message.to_string())?;
            good.require(&stale).is_err() && resident_check(&[stale, stale, stale], scope).is_err()
        }
        "foreign_object" => {
            let foreign = root(
                Scope {
                    object: 2,
                    generation,
                },
                &data,
                WIDTH,
            )
            .map_err(|message| message.to_string())?;
            good.require(&foreign).is_err()
                && resident_check(&[good, good, foreign], scope).is_err()
        }
        "wrong_width" => {
            let narrow = root(scope, &data, WIDTH / 2).map_err(|message| message.to_string())?;
            good.require(&narrow).is_err()
        }
        "missing_piece" => {
            let mut leaf = Leaf::new(scope, 0);
            leaf.push(&data[..width - 1])
                .map_err(|message| message.to_string())?;
            let partial = leaf.finish().map_err(|message| message.to_string())?;
            good.require(&partial).is_err()
        }
        "seam_tamper" => {
            let mut tampered = data.clone();
            tampered[piece_bytes(WIDTH, 25) as usize - 1] ^= 1;
            let changed = root(scope, &tampered, WIDTH).map_err(|message| message.to_string())?;
            good.require(&changed).is_err()
        }
        "out_of_order_join" => {
            let first = stripe(scope, 0, &data[..width]).map_err(|m| m.to_string())?;
            let second =
                stripe(scope, width as u32, &data[width..2 * width]).map_err(|m| m.to_string())?;
            second.join(first).is_err()
        }
        "duplicate_piece" => {
            let half = width / 2;
            let mut lanes = Vec::with_capacity(WIDTH);
            let mut leaf = Leaf::new(scope, 0);
            leaf.push(&data[..half]).map_err(|m| m.to_string())?;
            leaf.push(&data[..half]).map_err(|m| m.to_string())?;
            lanes.push(leaf.finish().map_err(|m| m.to_string())?);
            for lane in 1..WIDTH {
                let from = lane * width;
                lanes.push(
                    stripe(scope, from as u32, &data[from..from + width])
                        .map_err(|m| m.to_string())?,
                );
            }
            let duplicated = fold(lanes)?;
            good.require(&duplicated).is_err()
        }
        "early_piece" => {
            let record = Lane {
                starts: vec![0],
                first_ns: piece_bytes(WIDTH, 25) - 1,
                last_ns: stripe_bytes(WIDTH),
                finish_ns: stripe_bytes(WIDTH),
                digest: hex(&good.digest),
            };
            check_lane(&record, WIDTH, 25).is_err()
        }
        "owner_substitution" => {
            let stale = root(
                Scope {
                    object: 1,
                    generation: generation + 1,
                },
                &data,
                WIDTH,
            )
            .map_err(|message| message.to_string())?;
            central_compare(&good, &[good, stale]).is_err()
        }
        "single_owner" => central_compare(&good, &[good]).is_err(),
        "wrong_range" => {
            let shifted = Summary { start: 1, ..good };
            good.require(&shifted).is_err()
        }
        "oversized_piece" => {
            let mut leaf = Leaf::new(scope, (BODY_BYTES - 1) as u32);
            leaf.push(&data[..2]).is_err()
        }
        other => return Err(format!("unknown control kind {other}")),
    };
    Ok(rejected)
}
