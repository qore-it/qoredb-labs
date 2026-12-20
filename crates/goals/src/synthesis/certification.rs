//! Finite validation experiment. Symbols are not votes, permissions or evidence of a common cut.
use super::exchange::{Exchange, Step, compile, machine};
use crate::GoalError;

pub type Order = [u8; 4];
pub type Decisions = [u8; 4];
pub const SPLITS: [[u8; 2]; 3] = [[126, 127], [126, 128], [126, 129]];
pub const SHAPES: [Shape; 3] = [Shape::Independent, Shape::Hot, Shape::Cross];

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum Shape {
    Independent,
    Hot,
    Cross,
}

/// A code has meaning only in its own generated program and for the correct sender.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    program: &'a Program,
    right: bool,
    symbol: usize,
}

impl Message<'_> {
    pub fn symbol(self) -> usize {
        self.symbol
    }
}

pub struct Program(Decoder);

enum Decoder {
    Late(Exchange<Step<u8>>),
    Known(Order, Exchange<Decisions>),
}

fn local(state: [u8; 2]) -> Option<usize> {
    let [a, b] = state;
    (a <= 2 && b <= 2).then(|| usize::from(a) * 3 + usize::from(b))
}

pub fn states() -> impl Iterator<Item = [u8; 2]> {
    (0..9).map(|i| [i / 3, i % 3])
}

pub fn orders() -> Vec<Order> {
    let mut out = vec![];
    for a in 0..4 {
        for b in 0..4 {
            for c in 0..4 {
                if a != b && b != c && a != c {
                    out.push([a, b, c, 6 - a - b - c]);
                }
            }
        }
    }
    out
}

fn permutation(mut order: Order) -> bool {
    order.sort_unstable();
    order == [0, 1, 2, 3]
}

impl Program {
    /// State per key: 0 absent, 1 present at or before time 5, 2 present later.
    pub fn left(&self, state: [u8; 2]) -> Option<Message<'_>> {
        Some(Message {
            program: self,
            right: false,
            symbol: match &self.0 {
                Decoder::Late(p) => p.left(local(state)?)?,
                Decoder::Known(_, p) => p.left(local(state)?)?,
            },
        })
    }

    pub fn right(&self, state: [u8; 2]) -> Option<Message<'_>> {
        Some(Message {
            program: self,
            right: true,
            symbol: match &self.0 {
                Decoder::Late(p) => p.right(local(state)?)?,
                Decoder::Known(_, p) => p.right(local(state)?)?,
            },
        })
    }

    /// In serial order: 0 committed, 1 uniqueness failure, 2 read conflict.
    pub fn resolve(
        &self,
        left: Message<'_>,
        right: Message<'_>,
        order: Order,
    ) -> Option<Decisions> {
        if left.right
            || !right.right
            || !std::ptr::eq(left.program, self)
            || !std::ptr::eq(right.program, self)
        {
            return None;
        }
        match &self.0 {
            Decoder::Known(fixed, p) if *fixed == order => {
                p.answer(left.symbol, right.symbol, 0).copied()
            }
            Decoder::Late(p) if permutation(order) => {
                let mut pair = [left.symbol, right.symbol];
                let mut answers = [0; 4];
                for (result, t) in answers.iter_mut().zip(order) {
                    let step = p.answer(pair[0], pair[1], usize::from(t))?;
                    *result = step.answer;
                    pair = step.next;
                }
                Some(answers)
            }
            _ => None,
        }
    }

    pub fn symbols(&self) -> [usize; 2] {
        match &self.0 {
            Decoder::Late(p) => p.symbols(),
            Decoder::Known(_, p) => p.symbols(),
        }
    }
    pub fn decoder_entries(&self) -> usize {
        match &self.0 {
            Decoder::Late(p) => p.decoder_entries(),
            Decoder::Known(_, p) => p.decoder_entries(),
        }
    }
}

pub fn join(left_keys: [u8; 2], left: [u8; 2], right: [u8; 2]) -> Option<[u8; 4]> {
    if !SPLITS.contains(&left_keys) || local(left).is_none() || local(right).is_none() {
        return None;
    }
    let mut l = left.into_iter();
    let mut r = right.into_iter();
    Some(std::array::from_fn(|i| {
        if left_keys.contains(&(126 + i as u8)) {
            l.next().expect("two left keys")
        } else {
            r.next().expect("two right keys")
        }
    }))
}

// Each request originally observed an empty view. Only a successful write changes it.
fn serial<const N: usize>(
    shape: Shape,
    mut keys: [u8; 4],
    order: [u8; N],
    owns: [bool; 4],
) -> ([u8; N], [u8; 4]) {
    let result = order.map(|t| {
        let present = |k: usize| owns[k] && keys[k] != 0;
        let effective = |k: usize| owns[k] && keys[k] == 1;
        let (conflict, insert, key) = match shape {
            Shape::Independent => (false, true, usize::from(t)),
            Shape::Hot => (false, true, 0),
            Shape::Cross => match t {
                0 => (effective(1) || effective(2), true, 0),
                1 => (present(0), true, 3),
                2 => (present(3), false, 1),
                3 => (present(1), false, 2),
                _ => unreachable!("checked request"),
            },
        };
        if conflict {
            return 2;
        }
        if insert && present(key) {
            return 1;
        }
        if owns[key] {
            keys[key] = 1;
        }
        0
    });
    (result, keys)
}

/// Counterfactual: let each participant execute the order with only its own checks.
pub fn participant(
    shape: Shape,
    split: [u8; 2],
    state: [u8; 2],
    right: bool,
    order: Order,
) -> Option<Decisions> {
    if !permutation(order) {
        return None;
    }
    let owned = std::array::from_fn(|i| split.contains(&(126 + i as u8)) != right);
    let keys = if right {
        join(split, [0; 2], state)?
    } else {
        join(split, state, [0; 2])?
    };
    Some(serial(shape, keys, order, owned).0)
}

fn product<T>(split: [u8; 2], f: impl Fn([u8; 4]) -> T) -> Result<Vec<Vec<T>>, GoalError> {
    if !SPLITS.contains(&split) {
        return Err(GoalError::Invalid("not a balanced split".into()));
    }
    Ok(states()
        .map(|a| {
            states()
                .map(|b| f(join(split, a, b).expect("validated split")))
                .collect()
        })
        .collect())
}

/// Compile from individual actions only. No permutation or full-batch output is supplied.
pub fn generate(shape: Shape, split: [u8; 2]) -> Result<Program, GoalError> {
    let transitions = (0..4)
        .map(|t| {
            product(split, |state| {
                let ([answer], updated) = serial(shape, state, [t], [true; 4]);
                let mut next = [0; 2];
                for (i, v) in updated.into_iter().enumerate() {
                    let side = usize::from(!split.contains(&(126 + i as u8)));
                    next[side] = next[side] * 3 + usize::from(v);
                }
                Step { answer, next }
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Program(Decoder::Late(machine(&transitions)?)))
}

/// Stronger control: both senders are told the order before they speak.
pub fn ordered(shape: Shape, split: [u8; 2], order: Order) -> Result<Program, GoalError> {
    if !permutation(order) {
        return Err(GoalError::Invalid("not a permutation".into()));
    }
    let table = product(split, |keys| serial(shape, keys, order, [true; 4]).0)?;
    Ok(Program(Decoder::Known(order, compile(&[table])?)))
}

#[test]
fn reject_foreign_program_missing_state_swapped_sender_and_changed_order() {
    let p = generate(Shape::Cross, SPLITS[0]).unwrap();
    let order = [0, 1, 2, 3];
    let q = ordered(Shape::Cross, SPLITS[0], order).unwrap();
    let a = p.left([0, 0]).unwrap();
    let b = p.right([0, 0]).unwrap();
    assert_eq!(p.resolve(a, b, order), Some([0, 2, 0, 2]));
    assert!(p.resolve(b, a, order).is_none());
    assert!(p.resolve(a, q.right([0, 0]).unwrap(), order).is_none());
    assert!(
        q.resolve(
            q.left([0, 0]).unwrap(),
            q.right([0, 0]).unwrap(),
            [3, 2, 1, 0]
        )
        .is_none()
    );
    assert!(p.left([3, 0]).is_none());
    assert!(generate(Shape::Hot, [126, 126]).is_err());
    assert!(ordered(Shape::Cross, SPLITS[0], [1, 1, 2, 3]).is_err());
}
