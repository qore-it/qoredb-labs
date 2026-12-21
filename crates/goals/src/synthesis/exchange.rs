//! Synthesize two simultaneous messages for a finite function with a late public input.
use crate::GoalError;
use std::collections::BTreeMap;

type Result<T> = std::result::Result<T, GoalError>;

/// The decoder needs the public context, not the private inputs or the original oracle.
#[derive(Debug)]
pub struct Exchange<T> {
    left: Vec<usize>,
    right: Vec<usize>,
    width: [usize; 2],
    decode: Vec<T>,
}

impl<T> Exchange<T> {
    pub fn left(&self, state: usize) -> Option<usize> {
        self.left.get(state).copied()
    }

    pub fn right(&self, state: usize) -> Option<usize> {
        self.right.get(state).copied()
    }

    pub fn symbols(&self) -> [usize; 2] {
        self.width
    }

    pub fn decoder_entries(&self) -> usize {
        self.decode.len()
    }

    pub fn answer(&self, left: usize, right: usize, context: usize) -> Option<&T> {
        let [a, b] = self.width;
        if left >= a || right >= b || context >= self.decode.len() / (a * b) {
            return None;
        }
        self.decode.get((context * a + left) * b + right)
    }
}

fn classes<T: Ord>(signatures: impl Iterator<Item = Vec<T>>) -> (Vec<usize>, Vec<usize>) {
    let mut index = BTreeMap::new();
    let mut representatives = Vec::new();
    let codes = signatures
        .enumerate()
        .map(|(i, key)| {
            *index.entry(key).or_insert_with(|| {
                representatives.push(i);
                representatives.len() - 1
            })
        })
        .collect();
    (codes, representatives)
}

/// `answers[context][left state][right state]` must cover the full product.
/// Two local states can share a code iff no peer state and context distinguish them.
pub fn compile<T: Ord + Clone>(answers: &[Vec<Vec<T>>]) -> Result<Exchange<T>> {
    let n = answers.first().map_or(0, Vec::len);
    let m = answers.first().and_then(|a| a.first()).map_or(0, Vec::len);
    let size = answers.len().checked_mul(n).and_then(|v| v.checked_mul(m));
    if !matches!(size, Some(1..=262_144))
        || answers
            .iter()
            .any(|table| table.len() != n || table.iter().any(|row| row.len() != m))
    {
        return Err(GoalError::Invalid(
            "expected a bounded complete exchange relation".into(),
        ));
    }
    let (left, x) = classes((0..n).map(|i| answers.iter().flat_map(|table| &table[i]).collect()));
    let (right, y) = classes((0..m).map(|j| answers.iter().flatten().map(|row| &row[j]).collect()));
    let mut decode = Vec::with_capacity(answers.len() * x.len() * y.len());
    for table in answers {
        for &i in &x {
            for &j in &y {
                decode.push(table[i][j].clone());
            }
        }
    }
    Ok(Exchange {
        left,
        right,
        width: [x.len(), y.len()],
        decode,
    })
}

#[derive(Debug, Clone, PartialEq, Eq, Ord, PartialOrd)]
pub struct Step<T> {
    pub answer: T,
    pub next: [usize; 2],
}

/// Factor a finite machine into two local encoders and a closed transition program.
/// States with equal immediate answers must still split if successors diverge.
pub fn machine<T: Ord + Clone>(transitions: &[Vec<Vec<Step<T>>>]) -> Result<Exchange<Step<T>>> {
    machine_with_passes(transitions).map(|(table, _)| table)
}

pub(crate) fn machine_with_passes<T: Ord + Clone>(
    transitions: &[Vec<Vec<Step<T>>>],
) -> Result<(Exchange<Step<T>>, usize)> {
    let n = transitions.first().map_or(0, Vec::len);
    let m = transitions
        .first()
        .and_then(|t| t.first())
        .map_or(0, Vec::len);
    if !(1..=64).contains(&n)
        || !(1..=64).contains(&m)
        || !(1..=64).contains(&transitions.len())
        || transitions.iter().any(|t| {
            t.len() != n
                || t.iter()
                    .any(|r| r.len() != m || r.iter().any(|s| s.next[0] >= n || s.next[1] >= m))
        })
    {
        return Err(GoalError::Invalid(
            "invalid transition product or successor".into(),
        ));
    }
    let mut left = vec![0; n];
    let mut right = vec![0; m];
    for pass in 1..=n + m {
        let projected = transitions
            .iter()
            .map(|table| {
                table
                    .iter()
                    .map(|row| {
                        row.iter()
                            .map(|s| Step {
                                answer: s.answer.clone(),
                                next: [left[s.next[0]], right[s.next[1]]],
                            })
                            .collect()
                    })
                    .collect()
            })
            .collect::<Vec<_>>();
        let p = compile(&projected)?;
        if p.left == left && p.right == right {
            return Ok((p, pass));
        }
        left = p.left;
        right = p.right;
    }
    Err(GoalError::Invalid("inconsistent state refinement".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unseen_continuation_forces_an_initial_distinction() {
        let cell = |answer, i| {
            vec![Step {
                answer,
                next: [i, 0],
            }]
        };
        let mut t = vec![vec![cell(0, 0), cell(0, 2), cell(1, 2), cell(0, 0)]];
        let p = machine(&t).unwrap();
        assert_eq!(p.symbols(), [3, 1]);
        assert_eq!(p.left(0), p.left(3));
        let first = p.answer(p.left(1).unwrap(), 0, 0).unwrap();
        assert_eq!(first.answer, 0);
        assert_eq!(p.answer(first.next[0], 0, 0).unwrap().answer, 1);
        t[0][0][0].next[1] = 1;
        assert!(machine(&t).is_err());
    }

    #[test]
    fn missing_contexts_or_cells_do_not_supply_negative_facts() {
        assert!(compile::<u8>(&[]).is_err());
        assert!(compile::<u8>(&[vec![vec![]]]).is_err());
        assert!(compile(&[vec![vec![0, 1], vec![1]]]).is_err());
        assert!(compile(&[vec![vec![0]], vec![vec![0], vec![1]]]).is_err());
        assert!(compile(&[vec![vec![0u8; 513]; 512]]).is_err());
    }

    #[test]
    fn minimal_for_every_pair_of_two_by_two_boolean_tables() {
        for bits in 0..256u16 {
            let value = |k: usize, i: usize, j: usize| bits & (1 << (4 * k + 2 * i + j)) != 0;
            let tables = (0..2)
                .map(|k| {
                    (0..2)
                        .map(|i| (0..2).map(|j| value(k, i, j)).collect())
                        .collect()
                })
                .collect::<Vec<_>>();
            let p = compile(&tables).unwrap();
            for k in 0..2 {
                for i in 0..2 {
                    for j in 0..2 {
                        assert_eq!(
                            p.answer(p.left(i).unwrap(), p.right(j).unwrap(), k),
                            Some(&value(k, i, j))
                        );
                    }
                }
            }
            // Try every local partition; compare all colliding pairs of worlds.
            for a in 1..=2 {
                for b in 1..=2 {
                    let works = (0..2).all(|k| {
                        (0..4).all(|u| {
                            (0..4).all(|v| {
                                (u / 2 % a, u % 2 % b) != (v / 2 % a, v % 2 % b)
                                    || value(k, u / 2, u % 2) == value(k, v / 2, v % 2)
                            })
                        })
                    });
                    let [x, y] = p.symbols();
                    assert_eq!(works, a >= x && b >= y);
                }
            }
            assert_eq!(p.answer(0, 0, 2), None);
            assert_eq!(p.answer(usize::MAX, 0, 0), None);
            assert_eq!(p.left(2), None);
        }
    }
}
