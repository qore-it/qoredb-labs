//! Credit must be available before a whole group can become irreversible.
use qoredb_goals::{canonical::sha256_hex, synthesis::resident::WIDTH};
use serde_json::json;
use std::collections::VecDeque;

const PLAN: &[u8] = include_bytes!("../../../docs/research/delivery-admission-protocol.md");
const GENERATION: u64 = 3;

#[derive(Clone, Copy)]
struct Completion {
    generation: u64,
    through: usize,
    owner: u8,
}

struct Slot {
    position: usize,
    targets: u8,
    waiting: u8,
}

#[derive(Default)]
struct Window {
    head: usize,
    slots: Vec<Slot>,
}

impl Window {
    fn debt(&self, aligned: bool) -> usize {
        match self.slots.first() {
            Some(s) if aligned => self.head - s.position + 1,
            _ => self.slots.len(),
        }
    }

    fn offer(&mut self, group: &[u8], aligned: bool) -> bool {
        if group.is_empty()
            || group.iter().any(|m| !(1..=3).contains(m))
            || group.len() > WIDTH - self.debt(aligned)
        {
            return false;
        }
        for &targets in group {
            self.head += 1;
            self.slots.push(Slot {
                position: self.head,
                targets,
                waiting: targets,
            });
        }
        assert!(self.debt(aligned) <= WIDTH);
        true
    }

    // No old certificate creates credit for a newer position.
    fn confirm(&mut self, c: Completion) -> bool {
        if c.generation != GENERATION
            || !matches!(c.owner, 1 | 2)
            || !self
                .slots
                .iter()
                .any(|s| s.position == c.through && s.targets & c.owner != 0)
        {
            return false;
        }
        for s in &mut self.slots {
            if s.position <= c.through {
                s.waiting &= !c.owner;
            }
        }
        self.slots.retain(|s| s.waiting != 0);
        true
    }
}

// Earliest point at which progress would require waiting, additional
// installations or changing the group. No pre-credit for a fast future ACK.
fn run(offers: &[u8], width: usize, stop: u8, delay: usize, aligned: bool) -> usize {
    let mut window = Window::default();
    let mut arrivals = VecDeque::new();
    let mut through = [0; 2];
    for (turn, group) in offers.chunks_exact(width).enumerate() {
        // Independent control: scan the entire offered prefix, rather than
        // trusting the credit tracker's bounded slot set.
        let unpaid = || {
            offers[..turn * width]
                .iter()
                .enumerate()
                .filter_map(|(offset, &mask)| {
                    let due =
                        (0..2).any(|owner| mask & (1 << owner) != 0 && through[owner] <= offset);
                    due.then_some(offset)
                })
        };
        let expected = if aligned {
            unpaid().next().map_or(0, |oldest| turn * width - oldest)
        } else {
            unpaid().count()
        };
        assert_eq!(window.debt(aligned), expected);
        let entered = window.offer(group, aligned);
        assert_eq!(entered, expected + width <= WIDTH);
        if !entered {
            break;
        }
        for owner in [1, 2] {
            if stop & owner == 0
                && let Some(i) = group.iter().rposition(|m| m & owner != 0)
            {
                let c = Completion {
                    owner,
                    generation: GENERATION,
                    through: turn * width + i + 1,
                };
                arrivals.push_back((turn + delay, c));
            }
        }
        while arrivals.front().is_some_and(|(t, _)| *t == turn) {
            let (_, c) = arrivals.pop_front().unwrap();
            assert!(window.confirm(c));
            through[usize::from(c.owner - 1)] = c.through;
        }
    }
    window.head
}

#[test]
fn admission_before_delivery() {
    let mut totals = [0; 2];
    let mut hindsight_only = 0;
    for mut n in 0..3usize.pow(9) {
        let offers: [u8; 9] = std::array::from_fn(|_| {
            let mask = (n % 3 + 1) as u8;
            n /= 3;
            mask
        });
        for stop in [1, 2] {
            let aligned = run(&offers, 1, stop, 0, true);
            let union = run(&offers, 1, stop, 0, false);
            assert!(aligned <= union);
            totals[0] += usize::from(aligned == 9);
            totals[1] += usize::from(union == 9);
            let gaps = offers.iter().filter(|m| **m & stop != 0).count();
            if union < 9 && gaps <= WIDTH {
                hindsight_only += 1;
            }
        }
    }
    assert_eq!(
        totals,
        [2 * 3usize.pow(8), 2 * (3usize.pow(9) - 3 * 2usize.pow(8))]
    );
    assert_eq!(hindsight_only, 512);
    let mut waves = vec![];
    let mut sparse = [2; 64];
    sparse[0] = 3;
    for width in [1, 2, 4, 8] {
        let a = run(&sparse, width, 1, 0, true);
        let b = run(&sparse, width, 1, 0, false);
        let repeated = run(&[3; 64], width, 1, 0, false);
        assert_eq!((a, b, repeated), (8, if width == 8 { 8 } else { 64 }, 8));
        let delayed = [0, 1, 2, 4, 8].map(|delay| {
            let accepted = run(&[3; 64], width, 0, delay, false);
            assert_eq!(
                accepted,
                if width * (delay + 1) > WIDTH {
                    WIDTH
                } else {
                    64
                }
            );
            accepted
        });
        waves.push(json!({"width":width,"one_gap_aligned":a,"one_gap_union":b,
            "repeated_stall":repeated,"delayed_active":delayed}));
    }
    println!(
        "\nQOREDB_DELIVERY_ADMISSION {}",
        json!({
            "schema":"qoredb-goals/delivery-admission/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"qualification_evidence":false,"promotion":false,
            "deployment_authorized":false,"hardware_timing":false,
            "cases":2*3usize.pow(9),"all_nine_aligned":totals[0],"all_nine_union":totals[1],
            "hindsight_only":hindsight_only,"offered":64,"delay_in_groups":[0,1,2,4,8],
            "first_stop_after":waves
        })
    );
}

#[test]
fn no_credit_for_stale_or_incomplete_installation() {
    let mut w = Window::default();
    assert!(w.offer(&[3, 1, 1, 1, 1, 1, 1, 1], false));
    let receipt = Completion {
        generation: GENERATION,
        owner: 2,
        through: 1,
    };
    assert!(!w.confirm(Completion {
        generation: GENERATION - 1,
        ..receipt
    }));
    assert!(!w.confirm(Completion {
        through: 2,
        ..receipt
    }));
    assert!(!w.confirm(Completion {
        through: 9,
        ..receipt
    }));
    assert!(!w.confirm(Completion {
        owner: 3,
        ..receipt
    }));
    assert!(w.confirm(receipt));
    assert!(!w.offer(&[1], false));
    assert_eq!((w.head, w.debt(false)), (8, 8));
    assert!(w.confirm(Completion {
        owner: 1,
        through: 7,
        ..receipt
    }));
    assert!(!w.offer(&[1; 8], false));
    assert!(!w.confirm(receipt));
    assert!(w.offer(&[1; 7], false));
}
