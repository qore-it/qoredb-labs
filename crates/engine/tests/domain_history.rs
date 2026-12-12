//! Finite counterexamples and exact arithmetic for docs/domain-history.md.

use serde::Serialize;

#[path = "domain_history/interval.rs"]
mod interval;
#[path = "domain_history/rank.rs"]
mod rank;
#[path = "domain_history/trace.rs"]
mod trace;

use interval::{Answer, History, Ticket};
use rank::{Hit, Region};

const EMPTY_RANGE: std::ops::Range<usize> = 3..5;
type View = [Row; 6];

#[derive(Clone, Copy, Debug, Default, Serialize, PartialEq, Eq)]
struct Row {
    version: u64,
    length: i64,
    frequency: i64,
}

impl Row {
    fn new(version: u64, length: i64, frequency: i64) -> Self {
        assert!((0..=16).contains(&length) && (0..=length).contains(&frequency));
        Self {
            version,
            length,
            frequency,
        }
    }

    fn live(self) -> bool {
        self.length > 0
    }
}

fn full_rank(view: &[Row]) -> Hit {
    let total: i64 = view.iter().map(|r| r.length).sum();
    let count = view.iter().filter(|r| r.live()).count() as i64;
    view.iter()
        .enumerate()
        .filter(|(_, row)| row.frequency > 0)
        .map(|(key, row)| Hit {
            key,
            version: row.version,
            numerator: 4 * total * row.frequency,
            denominator: (4 * row.frequency + 1) * total + 3 * count * row.length,
        })
        .max_by(|a, b| {
            (a.numerator * b.denominator)
                .cmp(&(b.numerator * a.denominator))
                .then_with(|| b.key.cmp(&a.key))
        })
        .unwrap()
}

fn two_matches(second_frequency: i64) -> View {
    let mut rows = View::default();
    rows[0] = Row::new(0, 1, 1);
    rows[1] = Row::new(0, 4, second_frequency);
    rows
}

#[test]
fn unchanged_postings_and_the_old_winner_do_not_determine_the_new_winner() {
    let mut first = History::new(1, two_matches(1));
    let mut second = History::new(1, two_matches(2));
    let old = full_rank(&first.rows);
    assert_eq!(old, full_rank(&second.rows));
    let left = Ticket::new(&first, old.key);
    let right = Ticket::new(&second, old.key);
    let (a, b) = (first.cut, second.cut);
    let update = [(5, 14, 0)];
    let u = first.commit(&update);
    let v = second.commit(&update);
    assert_eq!(full_rank(&first.rows).key, 0);
    assert_eq!(full_rank(&second.rows).key, 1);
    assert_eq!(
        left.lift(first.cut, &u, &first.close(a)),
        Answer::EmptyAndRanked {
            at: first.cut,
            hit: full_rank(&first.rows),
            range_touched: false,
        }
    );
    assert_eq!(
        right.lift(second.cut, &v, &second.close(b)),
        Answer::Reevaluate
    );
}

#[test]
fn exact_winner_region_agrees_with_full_scoring_including_ties() {
    let candidates: Vec<_> = (1..=6)
        .flat_map(|l| (1..=l.min(3)).map(move |f| Row::new(0, l, f)))
        .collect();
    let mut reused = 0;
    let mut invalidated = 0;
    for &a in &candidates {
        for &b in &candidates {
            for &c in &candidates {
                for initial in [1, 16] {
                    let mut view = View::default();
                    view[..3].copy_from_slice(&[a, b, c]);
                    view[5] = Row::new(0, initial, 0);
                    let old = full_rank(&view);
                    let region = Region::new(&view, old.key);
                    for length in 1..=16 {
                        view[5] = Row::new(1, length, 0);
                        let expected = full_rank(&view);
                        let lifted = region.rescore(length - initial, 0);
                        assert_eq!(
                            lifted,
                            (expected.key == old.key).then_some(expected),
                            "{view:?}"
                        );
                        if lifted.is_some() {
                            reused += 1;
                        } else {
                            invalidated += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(reused + invalidated, 108_000);
    assert!(reused > 0 && invalidated > 0);
    println!("rank-region reused={reused} invalidated={invalidated} wrong=0");
}

#[test]
fn endpoint_reuse_does_not_erase_a_phantom_or_skip_a_feed_position() {
    let mut history = History::new(1, two_matches(2));
    let base = history.cut;
    let old = full_rank(&history.rows);
    let ticket = Ticket::new(&history, old.key);
    let first = history.commit(&[(3, 14, 0), (5, 12, 0)]);
    let intermediate = history.cut;
    assert!(history.rows[3].live());
    assert_ne!(full_rank(&history.rows).key, old.key);
    assert_eq!(
        ticket.lift(intermediate, &first, &history.close(base)),
        Answer::Reevaluate
    );

    let second = history.commit(&[(3, 0, 0), (5, 1, 0)]);
    let endpoint = history.cut;
    let closure = history.close(base);
    let both = first.clone().then(&second).unwrap();
    assert!(!history.rows[3].live());
    assert_eq!(history.rows[3].version, 2);
    let expected = full_rank(&history.rows);
    assert_eq!(expected.key, old.key);
    assert_ne!(expected, old);
    assert_eq!(
        ticket.lift(endpoint, &both, &closure),
        Answer::EmptyAndRanked {
            at: endpoint,
            hit: expected,
            range_touched: true,
        }
    );
    assert_eq!(history.feed, [first.clone(), second.clone()]);
    assert_eq!(
        ticket.lift(intermediate, &both, &closure),
        Answer::Unavailable
    );
    assert_eq!(
        ticket.lift(endpoint, &second, &closure),
        Answer::Unavailable
    );
    assert_eq!(ticket.lift(endpoint, &first, &closure), Answer::Unavailable);
    assert!(second.clone().then(&first).is_none());
    let mut omitted = both;
    omitted.omit(3);
    assert_eq!(
        ticket.lift(endpoint, &omitted, &closure),
        Answer::Unavailable
    );

    let third = history.commit(&[(0, 1, 1)]);
    assert_eq!(full_rank(&history.rows).version, 3);
    assert!(first.clone().then(&third).is_none());
    let left = first.clone().then(&second).unwrap().then(&third).unwrap();
    let right = first.then(&second.then(&third).unwrap()).unwrap();
    assert_eq!(left, right);
    assert_eq!(
        ticket.lift(history.cut, &left, &history.close(base)),
        Answer::Reevaluate
    );
}

#[test]
fn one_current_projection_cannot_override_a_phantom_or_a_foreign_cut() {
    let mut main = History::new(1, two_matches(2));
    let mut fork = History::new(2, main.rows);
    let (base, fork_base) = (main.cut, fork.cut);
    let ticket = Ticket::new(&main, 0);
    let step = main.commit(&[(4, 1, 0)]);
    assert_eq!(full_rank(&main.rows).key, 0);
    assert_eq!(
        ticket.lift(main.cut, &step, &main.close(base)),
        Answer::Reevaluate
    );
    let other = fork.commit(&[(5, 1, 0)]);
    let closure = fork.close(fork_base);
    assert_eq!(ticket.lift(fork.cut, &other, &closure), Answer::Unavailable);
    assert_eq!(ticket.lift(main.cut, &other, &closure), Answer::Unavailable);
    assert!(step.then(&fork.commit(&[(4, 1, 0)])).is_none());
}
