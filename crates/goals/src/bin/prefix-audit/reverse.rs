//! Independent backward feasibility for the frozen Prefix 020 mode contracts.
//!
//! For every prefix pair this module computes nondominated reverse labels: the
//! latest tolerable previous publication close, previous hot close and first
//! bulk close.  A wave is then scheduled backwards from its allowed close to
//! recover the latest legal preparation start, so no forward state is reused.
//!
//! The frozen plans put hot work only on lane zero, at most one `after_other`
//! job on lane zero, and no hot or dependent work on lane one.

#[path = "reverse/model.rs"]
mod model;
#[path = "reverse/space.rs"]
mod space;

use model::{Corner, INF, Mode, add};
use qoredb_goals::envelope::Plan;
use space::Space;

pub(super) fn feasible(p: &Plan, mode: &str, step: u64) -> bool {
    let mode = Mode::parse(mode);
    let space = Space::new(p, mode, step);
    let [a, b] = p.lanes.each_ref().map(Vec::len);
    let stride = b + 1;
    let index = |i: usize, j: usize| i * stride + j;
    let mut labels: Vec<Vec<Corner>> = vec![Vec::new(); (a + 1) * stride];
    labels[index(a, b)].push(Corner {
        c: INF,
        h: INF,
        b: INF,
    });
    for i in (0..=a).rev() {
        for j in (0..=b).rev() {
            if i == a && j == b {
                continue;
            }
            let limit = space.limit([i, j], p.hold_bytes);
            let hot = mode.gates() && space.hot_before[i] > 0;
            let bulk = j > 0;
            let mut bucket = Vec::new();
            let max_x = space.width.min(a - i);
            for x in 0..=max_x {
                let max_y = (space.width - x).min(b - j);
                for y in 0..=max_y {
                    if x + y == 0 {
                        continue;
                    }
                    let after = [i + x, j + y];
                    let Some(chunk) = space.build([i, j], after) else {
                        continue;
                    };
                    for corner in &labels[index(after[0], after[1])] {
                        for candidate in space.transit(&chunk, corner, limit, [i, j]) {
                            add(&mut bucket, candidate, hot, bulk);
                        }
                    }
                }
            }
            labels[index(i, j)] = bucket;
        }
    }
    !labels[0].is_empty()
}

#[cfg(test)]
#[path = "reverse/tests.rs"]
mod tests;
