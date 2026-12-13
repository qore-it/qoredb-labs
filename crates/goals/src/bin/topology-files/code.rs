//! Frozen protocol equations, direct GF solve and the packet read schemes.

use super::gf;
use serde::{Deserialize, Serialize};

pub const NODES: usize = 8;
pub const ROWS: usize = 16;
pub const COLS: usize = NODES * ROWS;
pub const PACKET: usize = 4096;
pub const DATA_NODES: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Scalar8,
    Array8,
}

impl Layout {
    pub fn name(self) -> &'static str {
        match self {
            Layout::Scalar8 => "Scalar8",
            Layout::Array8 => "Array8",
        }
    }

    pub fn array(self) -> bool {
        self == Layout::Array8
    }
}

/// `lambda_i = 2i` as a byte value.
pub fn lambda(node: usize) -> u8 {
    (2 * node) as u8
}

pub fn coords(nodes: &[usize]) -> Vec<usize> {
    let mut out = Vec::with_capacity(nodes.len() * ROWS);
    for &node in nodes {
        for row in 0..ROWS {
            out.push(node * ROWS + row);
        }
    }
    out
}

/// Three equations per row: `sum v`, `sum A_i v_i`, `sum lambda_i^2 v_i`.
pub fn equations(array: bool) -> Vec<Vec<u8>> {
    let mut matrix = vec![vec![0u8; COLS]; 3 * ROWS];
    for row in 0..ROWS {
        for node in 0..NODES {
            let col = node * ROWS + row;
            matrix[3 * row][col] ^= 1;
            matrix[3 * row + 1][col] ^= lambda(node);
            matrix[3 * row + 2][col] ^= gf::square(lambda(node));
            if array {
                let bit = node / 2;
                let parity = node % 2;
                if ((row >> bit) & 1) == parity {
                    matrix[3 * row + 1][node * ROWS + (row ^ (1 << bit))] ^= 1;
                }
            }
        }
    }
    matrix
}

/// Coordinates solved as `sum coefficient * read` byte-wise, free variables zero.
pub struct Operator {
    pub targets: Vec<usize>,
    pub coefs: Vec<Vec<u8>>,
}

impl Operator {
    pub fn apply(&self, reads: &[Vec<u8>]) -> Vec<Vec<u8>> {
        self.coefs
            .iter()
            .map(|row| {
                let mut out = vec![0u8; PACKET];
                for (coef, packet) in row.iter().zip(reads) {
                    gf::xor_scaled(&mut out, packet, *coef);
                }
                out
            })
            .collect()
    }

    pub fn weights(&self) -> Vec<usize> {
        self.coefs
            .iter()
            .map(|row| row.iter().filter(|&&c| c != 0).count())
            .collect()
    }
}

pub fn operator(eq: &[Vec<u8>], targets: &[usize], known: &[usize]) -> Result<Operator, String> {
    let m = eq.len();
    let n = m + known.len();
    let mut a = eq.to_vec();
    for &col in known {
        let mut unit = vec![0u8; COLS];
        unit[col] = 1;
        a.push(unit);
    }
    let mut track: Vec<Vec<u8>> = (0..n)
        .map(|i| (0..n).map(|j| u8::from(i == j)).collect())
        .collect();
    let pivots = gf::rref(&mut a, COLS, &mut track);
    let mut row_of = vec![usize::MAX; COLS];
    for (row, &col) in pivots.iter().enumerate() {
        row_of[col] = row;
    }
    let free: Vec<usize> = (0..COLS).filter(|col| row_of[*col] == usize::MAX).collect();
    let mut coefs = Vec::with_capacity(targets.len());
    for &target in targets {
        let row = row_of[target];
        // A pivot alone is not enough: the reduced row must be exactly the unit
        // vector, else a free variable still moves the target.
        if row == usize::MAX || free.iter().any(|&col| a[row][col] != 0) {
            return Err(format!("target coordinate {target} is not determined"));
        }
        coefs.push((0..known.len()).map(|j| track[row][m + j]).collect());
    }
    Ok(Operator {
        targets: targets.to_vec(),
        coefs,
    })
}

/// Systematic data nodes to the three parity nodes.
pub fn encode(layout: Layout, data: &[Vec<u8>]) -> Vec<Vec<Vec<u8>>> {
    let eq = equations(layout.array());
    let data_nodes: Vec<usize> = (0..DATA_NODES).collect();
    let parity_nodes: Vec<usize> = (DATA_NODES..NODES).collect();
    let op = operator(&eq, &coords(&parity_nodes), &coords(&data_nodes))
        .expect("parity block is invertible");
    let parity = op.apply(data);
    let mut nodes = vec![vec![vec![]; ROWS]; NODES];
    for (node, packets) in nodes.iter_mut().take(DATA_NODES).enumerate() {
        packets.clone_from(&data[node * ROWS..(node + 1) * ROWS].to_vec());
    }
    for (offset, packet) in parity.into_iter().enumerate() {
        nodes[DATA_NODES + offset / ROWS][offset % ROWS] = packet;
    }
    nodes
}

/// Rows selected from every helper for a full repair of `lost`.
pub fn selection(lost: usize) -> Vec<usize> {
    let bit = lost / 2;
    let parity = lost % 2;
    (0..ROWS)
        .filter(|row| ((row >> bit) & 1) == parity)
        .collect()
}

pub fn survivors(lost: usize, skip: usize) -> Vec<usize> {
    (0..NODES)
        .filter(|&node| node != lost && node != skip)
        .collect()
}

pub struct Scheme {
    pub helpers: Vec<usize>,
    pub rows: Vec<Vec<usize>>,
}

impl Scheme {
    /// Scalar8 reads all 16 rows from five helpers; Array8 reads its selected
    /// half from all six surviving helpers.
    pub fn build(layout: Layout, lost: usize, skip: usize) -> Scheme {
        let pool = survivors(lost, skip);
        match layout {
            Layout::Scalar8 => {
                let helpers = pool[..5].to_vec();
                let rows = vec![(0..ROWS).collect(); helpers.len()];
                Scheme { helpers, rows }
            }
            Layout::Array8 => Scheme {
                helpers: pool.clone(),
                rows: vec![selection(lost); pool.len()],
            },
        }
    }

    pub fn reads(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for (helper, rows) in self.helpers.iter().zip(&self.rows) {
            for &row in rows {
                out.push(helper * ROWS + row);
            }
        }
        out
    }

    pub fn packets(&self) -> usize {
        self.rows.iter().map(Vec::len).sum()
    }

    pub fn per_helper(&self) -> [usize; NODES] {
        let mut counts = [0usize; NODES];
        for (helper, rows) in self.helpers.iter().zip(&self.rows) {
            counts[*helper] = rows.len();
        }
        counts
    }
}

/// Single missing packet: coefficients over one packet per helper at one row.
///
/// Array8: the first and third equations at the row solve the lost symbol and
/// the withheld node's symbol from the six helper values. Scalar8: the three
/// equations at the row solve those two plus one unread helper.
pub fn point_coefs(layout: Layout, missing: usize, other: usize, helpers: &[usize]) -> Vec<u8> {
    if layout.array() {
        let det = gf::square(lambda(missing)) ^ gf::square(lambda(other));
        let scale = gf::inv(det);
        helpers
            .iter()
            .map(|&helper| {
                gf::mul(
                    gf::square(lambda(helper)) ^ gf::square(lambda(other)),
                    scale,
                )
            })
            .collect()
    } else {
        let unread = (0..NODES)
            .find(|node| *node != missing && *node != other && !helpers.contains(node))
            .expect("one unread helper");
        let points = [missing, other, unread];
        let matrix: Vec<Vec<u8>> = (0..3)
            .map(|power| {
                points
                    .iter()
                    .map(|&node| pow(lambda(node), power))
                    .collect()
            })
            .collect();
        let inverse = gf::invert(&matrix).expect("distinct lambda values give a Vandermonde basis");
        helpers
            .iter()
            .map(|&helper| {
                (0..3).fold(0u8, |acc, power| {
                    acc ^ gf::mul(inverse[0][power], pow(lambda(helper), power))
                })
            })
            .collect()
    }
}

fn pow(value: u8, power: usize) -> u8 {
    match power {
        0 => 1,
        1 => value,
        _ => gf::square(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_reads_eight_rows_of_the_lost_bit() {
        for lost in 0..NODES {
            let rows = selection(lost);
            assert_eq!(rows.len(), 8);
            for row in rows {
                assert_eq!((row >> (lost / 2)) & 1, lost % 2);
            }
        }
    }

    #[test]
    fn repair_operators_recover_missing_node_packets() {
        for layout in [Layout::Scalar8, Layout::Array8] {
            let data = crate::data::canonical(layout);
            let eq = equations(layout.array());
            for (lost, skip) in [(0usize, 1usize), (1, 0), (2, 5), (7, 3)] {
                let scheme = Scheme::build(layout, lost, skip);
                let known = scheme.reads();
                let op = operator(&eq, &coords(&[lost]), &known).unwrap();
                let reads: Vec<Vec<u8>> = known
                    .iter()
                    .map(|coord| data.nodes[coord / ROWS][coord % ROWS].clone())
                    .collect();
                let recovered = op.apply(&reads);
                for row in 0..ROWS {
                    assert_eq!(recovered[row], data.nodes[lost][row]);
                }
            }
        }
    }

    #[test]
    fn single_packet_schemes_recover_with_five_or_six_reads() {
        for layout in [Layout::Scalar8, Layout::Array8] {
            let data = crate::data::canonical(layout);
            for (missing, other) in [(0usize, 1usize), (1, 0), (3, 6)] {
                let helpers = survivors(missing, other);
                let used: Vec<usize> = match layout {
                    Layout::Array8 => helpers.clone(),
                    Layout::Scalar8 => helpers[..5].to_vec(),
                };
                let coefs = point_coefs(layout, missing, other, &used);
                assert_eq!(used.len(), if layout.array() { 6 } else { 5 });
                for row in 0..ROWS {
                    let mut packet = vec![0u8; PACKET];
                    for (helper, coef) in used.iter().zip(&coefs) {
                        crate::gf::xor_scaled(&mut packet, &data.nodes[*helper][row], *coef);
                    }
                    assert_eq!(packet, data.nodes[missing][row]);
                }
            }
        }
    }

    #[test]
    fn any_five_nodes_determine_the_rest() {
        for layout in [Layout::Scalar8, Layout::Array8] {
            let eq = equations(layout.array());
            for mask in 0..256u32 {
                if mask.count_ones() != 5 {
                    continue;
                }
                let keep: Vec<usize> = (0..NODES).filter(|node| mask >> node & 1 == 1).collect();
                let missing: Vec<usize> = (0..NODES).filter(|node| mask >> node & 1 == 0).collect();
                assert!(
                    operator(&eq, &coords(&missing), &coords(&keep)).is_ok(),
                    "{layout:?} keep {keep:?}"
                );
            }
        }
    }
}

#[cfg(test)]
mod floors {
    use super::*;

    #[test]
    fn four_zones_cannot_determine_one_missing_packet() {
        for layout in [Layout::Scalar8, Layout::Array8] {
            let eq = equations(layout.array());
            for missing in 0..NODES {
                for drop in 0..NODES {
                    if drop == missing {
                        continue;
                    }
                    let keep: Vec<usize> = (0..NODES)
                        .filter(|node| *node != missing && *node != drop)
                        .take(4)
                        .collect();
                    for row in [0usize, 7, 15] {
                        let target = [missing * ROWS + row];
                        assert!(
                            operator(&eq, &target, &coords(&keep)).is_err(),
                            "{layout:?} four zones {keep:?} determined {missing}/{row}"
                        );
                    }
                }
            }
        }
    }
}
