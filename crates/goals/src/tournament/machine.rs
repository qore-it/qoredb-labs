use super::*;
use crate::synthesis::exchange::{Exchange, Step, machine_with_passes};

pub(super) const LEFT: [[usize; 2]; 3] = [[0, 1], [0, 2], [0, 3]];
const RIGHT: [[usize; 2]; 3] = [[2, 3], [1, 3], [1, 2]];

/// Both predicates are monotone in this put-only language.
fn action(a: Action, keys: &mut Four, owns: u8) -> u8 {
    for (i, &state) in keys.iter().enumerate() {
        let bit = 1 << i;
        if owns & bit != 0
            && ((a.latest & bit != 0 && state != 0) || (a.effective & bit != 0 && state == 1))
        {
            return 2;
        }
    }
    let Some(k) = a.write else { return 3 };
    if owns & (1 << k) != 0 {
        if a.insert && keys[k as usize] != 0 {
            return 1;
        }
        keys[k as usize] = 1;
    }
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fact {
    Raw(u8),
    Symbol(u8),
    Verdicts(Four),
}

pub(super) struct Kernel {
    pub task: Task,
    pub split: usize,
    pub passes: usize,
    table: Exchange<Step<u8>>,
}

pub(super) fn scatter(split: usize, raw: [u8; 2]) -> Four {
    let mut state = [0; 4];
    for (code, [i, j]) in raw.into_iter().zip([LEFT[split], RIGHT[split]]) {
        state[i] = code / 3;
        state[j] = code % 3;
    }
    state
}

fn gather(split: usize, state: Four) -> [u8; 2] {
    [LEFT[split], RIGHT[split]].map(|[i, j]| state[i] * 3 + state[j])
}

impl Kernel {
    pub fn compile(task: Task, split: usize) -> Result<Self> {
        ensure(
            split < 3
                && task.actions.iter().all(|a| {
                    a.latest < 16 && a.effective < 16 && a.write.map_or(!a.insert, |k| k < 4)
                }),
            "invalid action or split",
        )?;
        let graphs = task.actions.map(|a| {
            (0..9)
                .map(|l| {
                    (0..9)
                        .map(|r| {
                            let mut state = scatter(split, [l, r]);
                            let answer = action(a, &mut state, 15);
                            Step {
                                answer,
                                next: gather(split, state).map(usize::from),
                            }
                        })
                        .collect()
                })
                .collect()
        });
        let (table, passes) = machine_with_passes(&graphs)?;
        ensure(
            table.decoder_entries() * 3 + 18 <= 1024,
            "transition template exceeds allowance",
        )?;
        Ok(Self {
            task,
            split,
            table,
            passes,
        })
    }

    pub fn entries(&self) -> usize {
        self.table.decoder_entries()
    }

    pub fn symbols(&self) -> [usize; 2] {
        self.table.symbols()
    }

    pub fn key(&self, state: Four, side: usize) -> u8 {
        gather(self.split, state)[side]
    }

    pub fn symbol(&self, side: usize, raw: u8) -> u8 {
        if side == 0 {
            self.table.left(raw.into())
        } else {
            self.table.right(raw.into())
        }
        .expect("validated state") as u8
    }

    pub fn private(&self, side: usize, raw: u8, order: Four) -> Four {
        let indices = [LEFT[self.split], RIGHT[self.split]][side];
        let owns = (1 << indices[0]) | (1 << indices[1]);
        let mut state = scatter(self.split, [raw; 2]);
        order.map(|t| action(self.task.actions[t as usize], &mut state, owns))
    }

    fn resolve(&self, mut pair: [u8; 2], order: Four) -> Option<Four> {
        let mut result = [0; 4];
        for (d, i) in result.iter_mut().zip(order) {
            let step = self
                .table
                .answer(pair[0].into(), pair[1].into(), i.into())?;
            *d = step.answer;
            pair = step.next.map(|n| n as u8);
        }
        Some(result)
    }

    // Grant even the local-verdict control the strongest exact merger.
    pub fn run(&self, facts: [Fact; 2], order: Four) -> Option<Four> {
        if let [Fact::Raw(a), Fact::Raw(b)] = facts {
            let mut keys = scatter(self.split, [a, b]);
            return Some(order.map(|t| action(self.task.actions[t as usize], &mut keys, 15)));
        }
        let options = [0, 1].map(|s| match facts[s] {
            Fact::Raw(x) => 1u16 << self.symbol(s, x),
            Fact::Symbol(x) => 1u16 << x,
            Fact::Verdicts(v) => (0..9)
                .filter(|&x| self.private(s, x, order) == v)
                .fold(0u16, |bits, x| bits | (1 << self.symbol(s, x))),
        });
        let mut result = None;
        let mut left = options[0];
        while left != 0 {
            let mut right = options[1];
            while right != 0 {
                let d = self.resolve(
                    [left.trailing_zeros() as u8, right.trailing_zeros() as u8],
                    order,
                )?;
                if result.is_some_and(|other| other != d) {
                    return None;
                }
                result = Some(d);
                right &= right - 1;
            }
            left &= left - 1;
        }
        result
    }
}
