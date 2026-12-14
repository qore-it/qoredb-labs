//! Array8 equations at arbitrary symbol width, reusing the frozen 019 solver.

use crate::store::Stripe;
use crate::t024::code::{self, Layout};
use crate::t024::gf;
use std::sync::OnceLock;

pub use crate::t024::code::{DATA_NODES, NODES, Operator, ROWS, Scheme};

pub const SLOTS: usize = DATA_NODES * ROWS;
pub const PARITY: usize = NODES * ROWS - SLOTS;
pub const HELPERS: usize = 6;

/// The multiplication table turns `apply` into one lookup and one XOR per byte.
fn tables() -> &'static Vec<[u8; 256]> {
    static TABLES: OnceLock<Vec<[u8; 256]>> = OnceLock::new();
    TABLES.get_or_init(|| {
        let mut table = vec![[0u8; 256]; 256];
        for (coefficient, row) in table.iter_mut().enumerate() {
            for (value, cell) in row.iter_mut().enumerate() {
                *cell = gf::mul(coefficient as u8, value as u8);
            }
        }
        table
    })
}

pub fn equations() -> Vec<Vec<u8>> {
    code::equations(true)
}

pub fn coords(nodes: &[usize]) -> Vec<usize> {
    code::coords(nodes)
}

pub fn survivors(lost: usize, skip: usize) -> Vec<usize> {
    code::survivors(lost, skip)
}

/// `coefs[t]` reads exactly `coefs[t].len()` packets of `width` bytes.
pub fn apply(coefs: &[Vec<u8>], reads: &[Vec<u8>], width: usize) -> Vec<Vec<u8>> {
    assert!(coefs.iter().all(|row| row.len() == reads.len()));
    assert!(reads.iter().all(|packet| packet.len() == width));
    let table = tables();
    let mut out = vec![vec![0u8; width]; coefs.len()];
    for (target, row) in coefs.iter().enumerate() {
        for (coefficient, packet) in row.iter().zip(reads) {
            match coefficient {
                0 => {}
                1 => {
                    for (dst, src) in out[target].iter_mut().zip(packet) {
                        *dst ^= *src;
                    }
                }
                value => {
                    let factor = &table[*value as usize];
                    for (dst, src) in out[target].iter_mut().zip(packet) {
                        *dst ^= factor[*src as usize];
                    }
                }
            }
        }
    }
    out
}

pub fn encode(slots: &[Vec<u8>], width: usize) -> Vec<Vec<Vec<u8>>> {
    assert_eq!(slots.len(), SLOTS);
    let eq = equations();
    let parity_nodes: Vec<usize> = (DATA_NODES..NODES).collect();
    let data_nodes: Vec<usize> = (0..DATA_NODES).collect();
    let operator = code::operator(&eq, &coords(&parity_nodes), &coords(&data_nodes))
        .expect("the parity block is invertible");
    let parity = apply(&operator.coefs, slots, width);
    let mut nodes = vec![vec![Vec::new(); ROWS]; NODES];
    for (node, rows) in nodes.iter_mut().take(DATA_NODES).enumerate() {
        for (row, packet) in rows.iter_mut().enumerate() {
            *packet = slots[node * ROWS + row].clone();
        }
    }
    for (index, packet) in parity.into_iter().enumerate() {
        nodes[DATA_NODES + index / ROWS][index % ROWS] = packet;
    }
    nodes
}

pub fn node_operator(eq: &[Vec<u8>], lost: usize, skip: usize) -> Result<Operator, String> {
    let scheme = Scheme::build(Layout::Array8, lost, skip);
    code::operator(eq, &coords(&[lost]), &scheme.reads())
        .map_err(|error| format!("node {lost}/{skip} operator: {error}"))
}

pub fn node_reads(lost: usize, skip: usize) -> Vec<usize> {
    Scheme::build(Layout::Array8, lost, skip).reads()
}

/// Five helpers plus the third missing node still determine the lost node.
pub fn five_operator(eq: &[Vec<u8>], lost: usize, keep: &[usize]) -> Result<Operator, String> {
    assert_eq!(keep.len(), NODES - 3);
    code::operator(eq, &coords(&[lost]), &coords(keep))
        .map_err(|error| format!("five helpers for {lost}: {error}"))
}

pub fn point_coefs(missing: usize, other: usize) -> Vec<u8> {
    let helpers = survivors(missing, other);
    code::point_coefs(Layout::Array8, missing, other, &helpers)
}

pub fn equation_count(shape: crate::store::Shape) -> usize {
    3 * ROWS * shape.inner
}

/// All three Array8 equations per row must hold at every byte offset.
pub fn equation_failures(stripe: &Stripe) -> usize {
    let eq = equations();
    let table = tables();
    let mut failures = 0usize;
    for offset in 0..stripe.shape.inner {
        for row in &eq {
            let mut total = 0u8;
            for (col, &coefficient) in row.iter().enumerate() {
                if coefficient == 0 {
                    continue;
                }
                let value = stripe.symbol(col / ROWS, col % ROWS)[offset];
                total ^= if coefficient == 1 {
                    value
                } else {
                    table[coefficient as usize][value as usize]
                };
            }
            failures += usize::from(total != 0);
        }
    }
    failures
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slots(width: usize) -> Vec<Vec<u8>> {
        (0..SLOTS)
            .map(|slot| {
                (0..width)
                    .map(|offset| ((slot * 37 + offset * 11 + 5) % 251) as u8)
                    .collect()
            })
            .collect()
    }

    #[test]
    fn variable_width_encode_repairs_a_lost_node() {
        let width = 9usize;
        let source = slots(width);
        let nodes = encode(&source, width);
        for (node, rows) in nodes.iter().take(DATA_NODES).enumerate() {
            for (row, packet) in rows.iter().enumerate() {
                assert_eq!(packet, &source[node * ROWS + row]);
            }
        }
        let eq = equations();
        for (lost, skip) in [(0usize, 1usize), (2, 5), (3, 7), (7, 0)] {
            let operator = node_operator(&eq, lost, skip).unwrap();
            let reads: Vec<Vec<u8>> = node_reads(lost, skip)
                .iter()
                .map(|&coord| nodes[coord / ROWS][coord % ROWS].clone())
                .collect();
            let recovered = apply(&operator.coefs, &reads, width);
            for row in 0..ROWS {
                assert_eq!(recovered[row], nodes[lost][row]);
            }
        }
    }

    #[test]
    fn five_helpers_recover_every_packet_of_a_lost_node() {
        let width = 7usize;
        let nodes = encode(&slots(width), width);
        let eq = equations();
        let lost = 4usize;
        let pool = survivors(lost, 1);
        assert_eq!(pool.len(), HELPERS);
        for omit in 0..HELPERS {
            let keep: Vec<usize> = pool
                .iter()
                .copied()
                .enumerate()
                .filter(|(index, _)| *index != omit)
                .map(|(_, node)| node)
                .collect();
            let operator = five_operator(&eq, lost, &keep).unwrap();
            let reads: Vec<Vec<u8>> = coords(&keep)
                .iter()
                .map(|&coord| nodes[coord / ROWS][coord % ROWS].clone())
                .collect();
            let recovered = apply(&operator.coefs, &reads, width);
            for row in 0..ROWS {
                assert_eq!(recovered[row], nodes[lost][row]);
            }
        }
    }

    #[test]
    fn one_missing_symbol_costs_six_helpers() {
        let width = 5usize;
        let nodes = encode(&slots(width), width);
        for (missing, other) in [(0usize, 1usize), (3, 6), (7, 2)] {
            let coefs = point_coefs(missing, other);
            let helpers = survivors(missing, other);
            assert_eq!(coefs.len(), HELPERS);
            for row in 0..ROWS {
                let reads: Vec<Vec<u8>> = helpers
                    .iter()
                    .map(|&node| nodes[node][row].clone())
                    .collect();
                let recovered = apply(std::slice::from_ref(&coefs), &reads, width);
                assert_eq!(recovered[0], nodes[missing][row]);
            }
        }
    }
}
