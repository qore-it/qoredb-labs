//! Fill a pure lane one slot at a time, without assuming consecutive fragments.
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn distribute(space: &[u8], remaining: u8, used: usize, emit: &mut impl FnMut(&[u8], usize)) {
    fn next(
        at: usize,
        space: &mut [u8],
        remaining: u8,
        used: usize,
        emit: &mut impl FnMut(&[u8], usize),
    ) {
        if remaining == 0 {
            emit(space, used);
            return;
        }
        if at == space.len() || remaining > space[at..].iter().sum() {
            return;
        }
        for v in 0..=space[at].min(remaining) {
            space[at] -= v;
            next(
                at + 1,
                space,
                remaining - v,
                used + usize::from(v > 0),
                emit,
            );
            space[at] += v;
        }
    }
    next(0, &mut space.to_vec(), remaining, used, emit);
}

fn minimum(width: u8, skip: bool) -> (usize, usize) {
    let lines = usize::from(width) / 2;
    let mut states = BTreeMap::from([(vec![8; lines], 0)]);
    let mut transitions = 0;
    for slot in 0..4 {
        let mut new = BTreeMap::new();
        for (space, cost) in &states {
            distribute(space, width, 0, &mut |left, used| {
                let mut key = left.to_vec();
                key.sort_unstable();
                let score = cost + if skip && slot == 0 { 0 } else { used };
                let old = new.entry(key).or_insert(score);
                *old = score.min(*old);
                transitions += 1;
            });
        }
        states = new;
    }
    assert_eq!(states.len(), 1);
    (states[&vec![0; lines]], transitions)
}

pub fn verify() -> Value {
    let (a, u) = minimum(12, false);
    let (b, v) = minimum(6, false);
    let (c, w) = minimum(12, true);
    let (d, x) = minimum(6, true);
    assert_eq!((a, b, c, d), (8, 6, 6, 3));
    // Partial Heddle tile: delete unused primary lines, use the
    // remaining slot masks unchanged and omit lines not touched.
    let mut partial = vec![];
    for slots in 1..=4 {
        let mut used = [false; 9];
        let mut shared = 0;
        for row in super::layout::SLOT_LINES.iter().take(slots) {
            for &line in row {
                shared += usize::from(used[line]);
                used[line] = true;
            }
        }
        let count = |v: &[bool]| v.iter().filter(|&&x| x).count() * 8;
        let (bytes, scan) = (count(&used), count(&used[..7]));
        assert_eq!(
            (bytes, scan),
            [(24, 16), (40, 24), (56, 40), (72, 56)][slots - 1]
        );
        assert_eq!(shared, slots - 1);
        partial.push(json!({"slots":slots,"bytes":bytes,"scan":scan,"shared_writes":shared}));
    }
    json!({"name_only":a,"ordinal_only":b,"slot_zero_spared":[c,d],
        "byte_allocations":u+v+w+x,"partial":partial})
}
