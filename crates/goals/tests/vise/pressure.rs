use super::{DAY, WEEK};
use serde_json::{Value, json};

pub struct Pressure {
    pub report: Value,
    pub prefix: u128,
    pub answers: u128,
    pub sectors: u128,
    pub drained: u128,
}

// Two old offers per 63-position block, from independent games.
// An exception after revelation can rescue one label, not one pair.
fn cut(pairs: u128, exceptions: u128) -> (u128, u128) {
    assert!(pairs.is_multiple_of(4));
    let answers = pairs.saturating_sub(exceptions);
    let touched = (3 * pairs / 4).saturating_sub(exceptions);
    let sectors = touched.max(answers.div_ceil(2));
    let single = pairs / 2;
    let witnessed = single.saturating_sub(exceptions)
        + (pairs / 4).saturating_sub(exceptions.saturating_sub(single) / 2);
    assert_eq!(sectors, witnessed);
    (answers, sectors)
}

// With w prepaid positions fixed before either suffix, removing both
// obligations of a pair saves 3/4 in expectation; just one saves 1/4.
fn prepaid(pairs: u128, w: u128, pending: u128) -> Value {
    assert!(w <= 2 * pairs);
    let single = w % 2;
    let double = pairs - w / 2 - single;
    let hits = (3 * double + 2 * single).div_ceil(4);
    let answers = (2 * pairs - w).div_ceil(2).saturating_sub(pending);
    let sectors = hits.saturating_sub(pending).max(answers.div_ceil(2));
    let (late, late_pages) = cut(pairs, pending + w);
    assert!(answers >= late && sectors >= late_pages);
    json!({"positions":w,"old_wide_extra_bytes":8*w,
        "remaining_answers":answers,"remaining_sectors":sectors,
        "after_reveal_answers":late,"after_reveal_sectors":late_pages})
}

// For even b cycle all four label pairs inside each component.
// A suffix demands two left groups and the complementary right groups.
// Assign it cyclically. Its b edges per endpoint can be left pending
// one for one wherever the old label is to be spared.
fn witness(b: usize) -> Value {
    let masks = [3, 5, 6, 9, 10, 12];
    let mut choices = 0;
    let mut saved = 0;
    let q = 4 * b * b;
    for first in masks {
        for second in masks {
            let mut histogram = [0; 3];
            let mut previous = [vec![0; 8 * b], vec![0; 8 * b]];
            let mut full = previous.clone();
            let mut protected = previous.clone();
            for i in 0..q {
                let group = i / (b * b);
                let mut flips = 0;
                for (game, mask) in [first, second].into_iter().enumerate() {
                    let left = group * b + (i / b) % b;
                    let right = (4 + group) * b + i % b;
                    let needs_left = mask & (1 << group) != 0;
                    let old_left = i & (1 << game) != 0;
                    previous[game][if old_left { left } else { right }] += 1;
                    full[game][if needs_left { right } else { left }] += 1;
                    if old_left == needs_left {
                        flips += 1;
                        protected[game][if old_left { left } else { right }] += 1;
                    }
                }
                histogram[flips] += 1;
            }
            assert_eq!(histogram, [q / 4, q / 2, q / 4]);
            for (game, mask) in [first, second].into_iter().enumerate() {
                assert!(previous[game].iter().all(|&n| n <= b));
                let mut remaining = protected[game].clone();
                let endpoints = |left: bool| {
                    (0..4)
                        .filter(|g| (mask & (1 << g) != 0) == left)
                        .flat_map(|g| (0..b).map(move |j| (g + if left { 0 } else { 4 }) * b + j))
                        .collect::<Vec<_>>()
                };
                let (l, r) = (endpoints(true), endpoints(false));
                assert_eq!((l.len(), r.len()), (2 * b, 2 * b));
                for (i, &x) in l.iter().enumerate() {
                    for (j, &y) in r.iter().enumerate() {
                        let v = if (i + j) % (2 * b) < b { x } else { y };
                        full[game][v] += 1;
                        if remaining[v] > 0 {
                            remaining[v] -= 1;
                            saved += 1;
                        }
                    }
                }
                assert!(full[game].iter().all(|&n| n == b));
                assert!(remaining.iter().all(|&n| n == 0));
            }
            choices += 1;
        }
    }
    assert_eq!(saved, q * choices);
    json!({"suffix_pairs":choices,"per_pair_histogram":[q/4,q/2,q/4],
        "matched_spares":saved,"clairvoyant_flips":0})
}

pub fn panel(n: u128, b: u128) -> Pressure {
    assert!(b.is_multiple_of(2) && n.is_multiple_of(1801));
    let game = 4 * b * b;
    let games = [1351, 450].map(|k| 2 * ((WEEK / 1801 * k) / (2 * game)));
    let g = games.iter().sum::<u128>();
    let p = game * g;
    let pairs = p / 2;
    let blocks = n / 63;
    assert!(p <= WEEK && WEEK - p < 4 * game && pairs <= blocks);
    assert!(n + WEEK < 1 << 48 && 2 * (n + WEEK) + g * 8 * b < 1 << 64);
    // Positions 0 and 32 in each old block. Even if every selected
    // position in a frame belongs to the smaller scope it fits.
    let most = (0..63)
        .map(|start| {
            (start..start + 1801)
                .filter(|x| matches!(x % 63, 0 | 32))
                .count()
        })
        .max()
        .unwrap();
    assert!(most < 450);
    for i in 0..64 {
        let a = (63 * i + 32) * 88;
        assert!((63 * i * 88 + 87) / 512 < a / 512);
        assert!((a + 87) / 512 < (63 * (i + 1) * 88) / 512);
    }
    assert!(pairs > 2 * DAY);
    let (answers, sectors) = cut(pairs, DAY);
    let (_, drained) = cut(pairs, 0);
    assert_eq!(sectors + DAY, drained);
    let single = (blocks / game).min(g) * game;
    let transitions = [
        0,
        DAY,
        pairs / 2 - 1,
        pairs / 2,
        pairs / 2 + 1,
        pairs - 1,
        pairs,
        pairs + 1,
    ]
    .map(|h| {
        let (a, s) = cut(pairs, h);
        json!({"pending":h,"answers":a,"sectors":s})
    });
    let packed_frames = (games[0] * game)
        .div_ceil(1351)
        .max((games[1] * game).div_ceil(450));
    let packed_ceiling = (1801 * packed_frames).div_ceil(63);
    assert!(answers.div_ceil(63) <= packed_ceiling && packed_ceiling < sectors);
    let prepayments = [0, 1, 2, DAY, p - 1, p].map(|w| prepaid(pairs, w, DAY));
    let report = json!({"capacity":b,"games_by_scope":games,"prefix":p,
        "suffix":p,"fresh_filler":WEEK-p,"old_filler":n-p,"old_complete_blocks":blocks,
        "paired_blocks":pairs,"corrections":answers,"tape_sectors":answers,"max_chosen_per_frame":most,
        "correction_sectors":sectors,"drained_answers":pairs,"drained_sectors":drained,
        "one_per_block":{"prefix":single,"min_sectors":single/2-DAY},
        "packed":{"min_sectors":answers.div_ceil(63),"whole_frame_upper":packed_ceiling},
        "pending_cuts":transitions,"prepayments":prepayments,
        "witness":witness(b as usize)});
    Pressure {
        report,
        prefix: p,
        answers,
        sectors,
        drained,
    }
}
