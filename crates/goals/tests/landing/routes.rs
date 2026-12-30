//! Huffman lengths for billions of equal-weight leaves without
//! constructing the tree. Pay at least 1.4 cells per retrieval bit.
use super::calendar::{Certificate, DAY, RAM, Tile};
use serde_json::{Value, json};
use std::collections::BTreeMap;

type Weights = BTreeMap<u128, u128>;

fn push(w: &mut Weights, weight: u128, count: u128) {
    if count > 0 && weight > 0 {
        *w.entry(weight).or_default() += count;
    }
}

fn prefix_cost(mut weights: Weights) -> u128 {
    let mut total = 0;
    while let Some((a, n)) = weights.pop_first() {
        // Pair all equal minima first. Their parents cannot be
        // smaller than any remaining item of this weight.
        push(&mut weights, a * 2, n / 2);
        total += a * 2 * (n / 2);
        if n % 2 == 1 {
            let Some((b, m)) = weights.pop_first() else {
                break;
            };
            push(&mut weights, b, m - 1);
            push(&mut weights, a + b, 1);
            total += a + b;
        }
    }
    total
}

pub struct Prices {
    pub cell_bytes: Vec<u128>,
    pub report: Value,
}

fn width(n: u128) -> u128 {
    u128::from(u128::BITS - (n - 1).leading_zeros())
}

fn pilot(members: u128, slots: u128) -> u128 {
    if members == 0 {
        return 0;
    }
    members * width(members.div_ceil(slots))
}

pub fn price(cert: &Certificate, tile: Tile) -> Prices {
    let mut published = Weights::new();
    let (mut peak_bits, mut peak_day, mut fixed_bits, mut bytes, mut overlap) = (0, 0, 0, 0, 0);
    let (mut last, mut construction, mut days) = (0, 0, 0);
    let mut most_overlap = 0;
    let mut cell_bytes = vec![];
    let day_pilot =
        DAY / tile.size * pilot(tile.size, tile.slots) + pilot(DAY % tile.size, tile.slots);
    let (mut settled_pilot, mut pilot_peak, mut flat_peak, mut pages) = (0, 0, 0, 0);
    for &batch in &cert.batches {
        let mut current = published.clone();
        for i in 1..=batch {
            days += 1u128;
            if i == batch {
                push(&mut published, DAY * batch as u128, 1);
                settled_pilot += pilot(DAY * batch as u128, 21);
                pages += (DAY * batch as u128).div_ceil(21);
                current = published.clone();
            } else {
                push(&mut current, tile.size, DAY / tile.size);
                push(&mut current, DAY % tile.size, 1);
            }
            assert_eq!(current.iter().map(|(v, n)| v * n).sum::<u128>(), days * DAY);
            let symbols = current.values().sum::<u128>();
            let bits = prefix_cost(current.clone());
            let fixed = width(symbols) * days * DAY;
            let open = if i == batch { 0 } else { i as u128 };
            let pilot = settled_pilot + open * day_pilot;
            pilot_peak = pilot_peak.max((7 * (bits + pilot)).div_ceil(40));
            flat_peak =
                flat_peak.max((7 * width(pages + open * tile.pages) * days * DAY).div_ceil(40));
            assert!(bits <= fixed);
            if bits > peak_bits {
                (peak_bits, peak_day) = (bits, days);
            }
            fixed_bits = fixed_bits.max(fixed);
            let next = (7 * bits).div_ceil(40);
            cell_bytes.push(next);
            if last + next > overlap {
                (overlap, most_overlap) = (last + next, days);
            }
            last = next;
            bytes = bytes.max(next);
            construction += next;
        }
    }
    let within = bytes <= RAM;
    assert!(peak_bits >= cert.lower && overlap >= cert.double_buffer_floor());
    let report = json!({"peak_depth_bits":peak_bits,"peak_day":peak_day,"peak_fixed_bits":fixed_bits,
        "min_with_page_pilot_bytes":pilot_peak,"min_flat_page_label_bytes":flat_peak,
        "min_cell_bytes":bytes,"min_two_generation_bytes":overlap,"overlap_cut":most_overlap,
        "one_copy_not_excluded":within,"two_generations_not_excluded":overlap<=RAM,
        "min_full_rebuild_writes":construction,"one_copy_largest_rebuild_write_check_bps":(2*bytes).div_ceil(86400),
        "membership_only":true});
    Prices { cell_bytes, report }
}

#[test]
fn repeated_weights_match_expanded_queue() {
    use std::{cmp::Reverse, collections::BinaryHeap};
    for a in 1..=18 {
        for b in 0..=14 {
            for c in 0..=9 {
                let mut heap = BinaryHeap::new();
                let mut compact = Weights::new();
                for (w, n) in [(1, a), (3, b), (6, c), (25, c % 4)] {
                    push(&mut compact, w, n);
                    for _ in 0..n {
                        heap.push(Reverse(w));
                    }
                }
                let mut bits = 0;
                while heap.len() > 1 {
                    let n = heap.pop().unwrap().0 + heap.pop().unwrap().0;
                    bits += n;
                    heap.push(Reverse(n));
                }
                assert_eq!(prefix_cost(compact), bits);
            }
        }
    }
}
