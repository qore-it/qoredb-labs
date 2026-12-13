//! Exact repair from authenticated packets. Coverage is checked separately.
#[cfg(test)]
mod algebra;
mod gf;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Layout {
    Four,
    Three,
    Pair,
    Access,
    Edge,
}

pub const ALL: [Layout; 5] = [
    Layout::Four,
    Layout::Three,
    Layout::Pair,
    Layout::Access,
    Layout::Edge,
];

/// Edges of K4 in the order the edge layout assigns packets.
const EDGES: [(usize, usize); 6] = [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)];
/// Edge index of each zone's three stored packets, ascending.
const ZONE_EDGES: [[usize; 3]; 4] = [[0, 1, 2], [0, 3, 4], [1, 3, 5], [2, 4, 5]];
/// Packet pairs of one Access zone, in packet-index order.
const ACCESS_PAIRS: [[usize; 2]; 6] = [[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]];
/// The only two-packet read per helper that spans a lost Access zone; the
/// two vector equations force the same packet positions on every helper.
const ACCESS_REPAIR_PAIR: [usize; 4] = [1, 4, 0, 5];

impl Layout {
    /// Number of equal contiguous data packets the raw payload is split into.
    pub fn data_packets(self) -> usize {
        match self {
            Layout::Four => 1,
            Layout::Three => 4,
            Layout::Pair => 2,
            Layout::Access => 8,
            Layout::Edge => 5,
        }
    }

    /// Number of packets stored by one zone.
    pub fn zone_packets(self) -> usize {
        match self {
            Layout::Four => 1,
            Layout::Three => 3,
            Layout::Pair => 1,
            Layout::Access => 4,
            Layout::Edge => 3,
        }
    }

    /// Generator coefficients, zone-major and packet-major, each packet's
    /// coefficients ordered exactly as the contiguous data packets.
    pub fn rows(self) -> [Vec<Vec<u8>>; 4] {
        match self {
            Layout::Four => std::array::from_fn(|_| vec![vec![1u8]]),
            Layout::Three => std::array::from_fn(|z| {
                (0..4)
                    .filter(|&j| j != z)
                    .map(|j| {
                        let mut coeffs = vec![0u8; 4];
                        coeffs[j] = 1;
                        coeffs
                    })
                    .collect::<Vec<_>>()
            }),
            Layout::Pair => [
                vec![vec![1, 0]],
                vec![vec![0, 1]],
                vec![vec![1, 1]],
                vec![vec![1, 2]],
            ],
            Layout::Access => access_rows(),
            Layout::Edge => edge_rows(),
        }
    }

    /// Split `data` contiguously into equal data packets and apply `rows`.
    pub fn encode(self, data: &[u8]) -> Result<[Vec<Vec<u8>>; 4], String> {
        let k = self.data_packets();
        if !data.len().is_multiple_of(k) {
            return Err(format!(
                "payload length {} is not a multiple of {k} data packets",
                data.len()
            ));
        }
        let len = data.len() / k;
        let rows = self.rows();
        if len == 0 {
            return Ok(std::array::from_fn(|z| {
                rows[z].iter().map(|_| Vec::new()).collect()
            }));
        }
        let parts: Vec<&[u8]> = data.chunks_exact(len).collect();
        Ok(std::array::from_fn(|z| {
            rows[z]
                .iter()
                .map(|coeffs| combine_parts(coeffs, &parts, len))
                .collect()
        }))
    }

    /// Balance reads over rotations, excluding the optional unavailable helper.
    pub fn recipe(
        self,
        lost: usize,
        skip: Option<usize>,
        rotation: usize,
    ) -> Result<Vec<(usize, usize)>, String> {
        if lost >= 4 {
            return Err(format!("lost zone {lost} is out of range"));
        }
        if let Some(s) = skip {
            if s >= 4 {
                return Err(format!("skipped helper {s} is out of range"));
            }
            if s == lost {
                return Err("skipped helper is the lost zone".to_string());
            }
        }
        let avail: Vec<usize> = others(lost)
            .into_iter()
            .filter(|&h| Some(h) != skip)
            .collect();
        let mut reads = Vec::new();
        match self {
            Layout::Four => {
                let h = avail[rotation % avail.len()];
                reads.push((h, 0));
            }
            Layout::Three => {
                for quarter in (0..4).filter(|&j| j != lost) {
                    let cand: Vec<usize> =
                        avail.iter().copied().filter(|&h| h != quarter).collect();
                    if cand.is_empty() {
                        return Err(format!(
                            "no surviving zone holds quarter {quarter} of lost zone {lost}"
                        ));
                    }
                    let h = cand[(rotation % cand.len() + quarter) % cand.len()];
                    reads.push((h, three_slot(h, quarter)));
                }
            }
            Layout::Pair => {
                if avail.len() >= 3 {
                    let start = rotation % 3;
                    reads.push((avail[start], 0));
                    reads.push((avail[(start + 1) % 3], 0));
                } else {
                    reads.push((avail[0], 0));
                    reads.push((avail[1], 0));
                }
            }
            Layout::Access => {
                if avail.len() >= 3 {
                    let pair = ACCESS_PAIRS[ACCESS_REPAIR_PAIR[lost]];
                    for &h in &avail {
                        reads.push((h, pair[0]));
                        reads.push((h, pair[1]));
                    }
                } else {
                    for &h in &avail {
                        for pi in 0..4 {
                            reads.push((h, pi));
                        }
                    }
                }
            }
            Layout::Edge => {
                if avail.len() >= 3 {
                    for &h in &avail {
                        reads.push((h, edge_slot(h, lost)?));
                    }
                } else {
                    let (full, part) = if rotation.is_multiple_of(2) {
                        (avail[0], avail[1])
                    } else {
                        (avail[1], avail[0])
                    };
                    for (slot, _) in ZONE_EDGES[full].iter().enumerate() {
                        reads.push((full, slot));
                    }
                    let absent = skip.ok_or("Edge fallback needs a skipped helper")?;
                    for other in [lost, absent] {
                        reads.push((part, edge_slot(part, other)?));
                    }
                }
            }
        }
        reads.sort_unstable();
        if reads.windows(2).any(|w| w[0] == w[1]) {
            return Err(format!("{self:?} recipe repeats a raw read"));
        }
        Ok(reads)
    }

    /// Restore the lost zone's packets from exactly the raw reads supplied.
    pub fn repair(
        self,
        lost: usize,
        packets: &[(usize, usize, Vec<u8>)],
    ) -> Result<Vec<Vec<u8>>, String> {
        if lost >= 4 {
            return Err(format!("lost zone {lost} is out of range"));
        }
        let p = self.zone_packets();
        let k = self.data_packets();
        let len = self.check_reads(packets, Some(lost))?;
        if packets.is_empty() {
            return Err("repair needs raw packet reads".to_string());
        }
        if self != Layout::Four && helper_zones(packets) < 2 {
            return Err(format!(
                "{self:?} cannot restore from one surviving helper; a third zone loss is refused"
            ));
        }
        let rows = self.rows();
        let mut work = equations(&rows, packets);
        let pivots = gf::reduce(&mut work, k);
        if pivots.is_empty() {
            return Err("raw reads carry no information".to_string());
        }
        let mut out = Vec::with_capacity(p);
        for (pi, target) in rows[lost].iter().enumerate() {
            let mult = gf::multipliers(&work, &pivots, target).ok_or_else(|| {
                format!("raw reads cannot reconstruct {self:?} zone {lost} packet {pi}")
            })?;
            out.push(gf::combine(&mult, &work, len));
        }
        Ok(out)
    }

    /// Recover the raw payload from one or two full surviving zones.
    pub fn decode(self, packets: &[(usize, usize, Vec<u8>)]) -> Result<Vec<u8>, String> {
        let p = self.zone_packets();
        let k = self.data_packets();
        if !packets.len().is_multiple_of(p) {
            return Err(format!(
                "{self:?} decode needs whole zones of {p} packets, got {}",
                packets.len()
            ));
        }
        let whole = packets.len() / p;
        let allowed = if self == Layout::Four { 1..=2 } else { 2..=2 };
        if !allowed.contains(&whole) {
            return Err(format!(
                "{self:?} decode needs {} full zones, got {whole}",
                if self == Layout::Four {
                    "one or two"
                } else {
                    "two"
                }
            ));
        }
        let len = self.check_reads(packets, None)?;
        if helper_zones(packets) != whole {
            return Err(format!("{self:?} decode needs {whole} complete zones"));
        }
        let mut work = equations(&self.rows(), packets);
        let pivots = gf::reduce(&mut work, k);
        if pivots.len() != k {
            return Err(format!(
                "{self:?} pair spans {} of {k} data packets",
                pivots.len()
            ));
        }
        let mut out = Vec::with_capacity(len * k);
        for j in 0..k {
            let mut target = vec![0u8; k];
            target[j] = 1;
            let mult = gf::multipliers(&work, &pivots, &target)
                .ok_or_else(|| format!("{self:?} pair does not span data packet {j}"))?;
            out.extend(gf::combine(&mult, &work, len));
        }
        Ok(out)
    }

    fn check_reads(
        &self,
        packets: &[(usize, usize, Vec<u8>)],
        lost: Option<usize>,
    ) -> Result<usize, String> {
        let p = self.zone_packets();
        let mut seen = [[false; 4]; 4];
        let mut len = None;
        for (z, pi, bytes) in packets {
            if *z >= 4 {
                return Err(format!("zone {z} is out of range"));
            }
            if *pi >= p {
                return Err(format!("{self:?} packet index {pi} is out of range"));
            }
            if seen[*z][*pi] {
                return Err(format!("duplicate read of zone {z} packet {pi}"));
            }
            seen[*z][*pi] = true;
            if lost == Some(*z) {
                return Err(format!("lost zone {z} cannot be a raw read source"));
            }
            match len {
                None => len = Some(bytes.len()),
                Some(l) if l != bytes.len() => {
                    return Err(format!("packet lengths differ: {l} versus {}", bytes.len()));
                }
                Some(_) => {}
            }
        }
        Ok(len.unwrap_or(0))
    }
}

fn equations(rows: &[Vec<Vec<u8>>; 4], packets: &[(usize, usize, Vec<u8>)]) -> Vec<gf::Row> {
    packets
        .iter()
        .map(|(z, p, bytes)| gf::Row {
            coeffs: rows[*z][*p].clone(),
            bytes: bytes.clone(),
        })
        .collect()
}

fn others(lost: usize) -> [usize; 3] {
    match lost {
        0 => [1, 2, 3],
        1 => [0, 2, 3],
        2 => [0, 1, 3],
        _ => [0, 1, 2],
    }
}

fn helper_zones(packets: &[(usize, usize, Vec<u8>)]) -> usize {
    let mut zones = [false; 4];
    for (z, _, _) in packets {
        if *z < 4 {
            zones[*z] = true;
        }
    }
    zones.iter().filter(|&&s| s).count()
}

fn combine_parts(coeffs: &[u8], parts: &[&[u8]], len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for (j, &c) in coeffs.iter().enumerate() {
        if c != 0 {
            gf::xor_scaled(&mut out, parts[j], c);
        }
    }
    out
}

/// Packet slot holding quarter `quarter` inside zone `zone`.
fn three_slot(zone: usize, quarter: usize) -> usize {
    if quarter < zone { quarter } else { quarter - 1 }
}

fn zone_edge_slot(zone: usize, edge: usize) -> Option<usize> {
    ZONE_EDGES[zone].iter().position(|&e| e == edge)
}

fn edge_slot(zone: usize, other: usize) -> Result<usize, String> {
    if zone >= 4 || other >= 4 {
        return Err("zone index is out of range".to_string());
    }
    if zone == other {
        return Err("a zone is not its own neighbour".to_string());
    }
    let edge = EDGES
        .iter()
        .position(|&(a, b)| (a == zone && b == other) || (a == other && b == zone))
        .ok_or_else(|| format!("zones {zone} and {other} share no edge"))?;
    zone_edge_slot(zone, edge).ok_or_else(|| format!("zone {zone} holds no edge {edge}"))
}

fn edge_rows() -> [Vec<Vec<u8>>; 4] {
    std::array::from_fn(|z| {
        ZONE_EDGES[z]
            .iter()
            .map(|&edge| {
                if edge < 5 {
                    let mut coeffs = vec![0u8; 5];
                    coeffs[edge] = 1;
                    coeffs
                } else {
                    vec![1u8; 5]
                }
            })
            .collect()
    })
}

/// `A_i` from the frozen protocol: diagonal `2i`, plus a one at the
/// flipped column wherever row bit `i/2` equals `i mod 2`.
fn access_matrices() -> [[[u8; 4]; 4]; 4] {
    let mut a = [[[0u8; 4]; 4]; 4];
    for (i, matrix) in a.iter_mut().enumerate() {
        let diag = gf::mul(2, i as u8);
        let bit = i / 2;
        for (r, row) in matrix.iter_mut().enumerate() {
            row[r] = diag;
            if ((r >> bit) & 1) == (i & 1) {
                row[r ^ (1 << bit)] ^= 1;
            }
        }
    }
    a
}

/// Zones 0 and 1 systematic; zones 2 and 3 solved from
/// `v0+v1+v2+v3=0` and `A0v0+A1v1+A2v2+A3v3=0`.
fn access_rows() -> [Vec<Vec<u8>>; 4] {
    let k = 8;
    let a = access_matrices();
    let mut m = [[0u8; 8]; 8];
    for r in 0..4 {
        m[r][r] = 1;
        m[r][4 + r] = 1;
    }
    for r in 0..4 {
        for c in 0..4 {
            m[4 + r][c] = a[2][r][c];
            m[4 + r][4 + c] = a[3][r][c];
        }
    }
    let matrix: Vec<Vec<u8>> = m.iter().map(|r| r.to_vec()).collect();
    let inv = gf::invert(&matrix).expect("Access systematic system is invertible");
    let mut out: [Vec<Vec<u8>>; 4] = std::array::from_fn(|_| vec![vec![0u8; k]; 4]);
    for j in 0..k {
        let mut rhs = [0u8; 8];
        if j < 4 {
            rhs[j] = 1;
            for r in 0..4 {
                rhs[4 + r] = a[0][r][j];
            }
        } else {
            rhs[j - 4] = 1;
            for r in 0..4 {
                rhs[4 + r] = a[1][r][j - 4];
            }
        }
        let mut v = [0u8; 8];
        for (row, slot) in inv.iter().zip(v.iter_mut()) {
            let mut sum = 0u8;
            for q in 0..8 {
                sum ^= gf::mul(row[q], rhs[q]);
            }
            *slot = sum;
        }
        for r in 0..4 {
            out[2][r][j] = v[r];
            out[3][r][j] = v[4 + r];
        }
    }
    for r in 0..4 {
        out[0][r][r] = 1;
        out[1][r][4 + r] = 1;
    }
    out
}
