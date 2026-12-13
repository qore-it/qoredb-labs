//! GF(256) with modulus 0x11d, one element per byte offset.

const fn tables() -> ([u8; 512], [u8; 256]) {
    let mut exp = [0u8; 512];
    let mut log = [0u8; 256];
    let mut x: u16 = 1;
    let mut i = 0;
    while i < 255 {
        exp[i] = x as u8;
        log[x as usize] = i as u8;
        x <<= 1;
        if x & 0x100 != 0 {
            x ^= 0x11d;
        }
        i += 1;
    }
    let mut j = 255;
    while j < 512 {
        exp[j] = exp[j - 255];
        j += 1;
    }
    (exp, log)
}

const TABLES: ([u8; 512], [u8; 256]) = tables();
const EXP: [u8; 512] = TABLES.0;
const LOG: [u8; 256] = TABLES.1;

pub(super) fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + LOG[b as usize] as usize]
    }
}

pub(super) fn inv(a: u8) -> u8 {
    debug_assert!(a != 0, "inverse of zero");
    EXP[255 - LOG[a as usize] as usize]
}

/// 256-entry multiplication table for one coefficient.
fn mul_table(c: u8) -> [u8; 256] {
    let mut t = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        t[i] = mul(c, i as u8);
        i += 1;
    }
    t
}

fn tables_mul() -> Box<[[u8; 256]; 256]> {
    let mut all = Box::new([[0u8; 256]; 256]);
    for (c, table) in all.iter_mut().enumerate() {
        *table = mul_table(c as u8);
    }
    all
}

use std::sync::OnceLock;

fn mul_tables() -> &'static [[u8; 256]; 256] {
    static MUL: OnceLock<Box<[[u8; 256]; 256]>> = OnceLock::new();
    MUL.get_or_init(tables_mul)
}

pub(super) fn table(c: u8) -> &'static [u8; 256] {
    &mul_tables()[c as usize]
}

/// `dst ^= c * src` byte-wise.
pub(super) fn xor_scaled(dst: &mut [u8], src: &[u8], c: u8) {
    match c {
        0 => {}
        1 => dst.iter_mut().zip(src).for_each(|(d, s)| *d ^= s),
        _ => {
            let t = table(c);
            dst.iter_mut()
                .zip(src)
                .for_each(|(d, s)| *d ^= t[*s as usize]);
        }
    }
}

pub(super) fn scale(bytes: &mut [u8], c: u8) {
    if c == 0 {
        bytes.fill(0);
    } else if c != 1 {
        let t = table(c);
        for d in bytes.iter_mut() {
            *d = t[*d as usize];
        }
    }
}

/// One reduced system row: coefficients over the data packets and the
/// corresponding transformed payload.
#[derive(Default)]
pub(super) struct Row {
    pub coeffs: Vec<u8>,
    pub bytes: Vec<u8>,
}

/// Full Gauss-Jordan reduction. Returns the pivot column of each kept row;
/// rows beyond the rank are dropped.
pub(super) fn reduce(rows: &mut Vec<Row>, k: usize) -> Vec<usize> {
    let mut pivots = Vec::new();
    let mut next = 0usize;
    for col in 0..k {
        let Some(picked) = (next..rows.len()).find(|&i| rows[i].coeffs[col] != 0) else {
            continue;
        };
        rows.swap(next, picked);
        let inv_pivot = inv(rows[next].coeffs[col]);
        let mut pivot = std::mem::take(&mut rows[next]);
        if inv_pivot != 1 {
            for c in pivot.coeffs.iter_mut() {
                *c = mul(*c, inv_pivot);
            }
            scale(&mut pivot.bytes, inv_pivot);
        }
        for (i, row) in rows.iter_mut().enumerate() {
            if i == next {
                continue;
            }
            let f = row.coeffs[col];
            if f != 0 {
                for (c, p) in row.coeffs.iter_mut().zip(&pivot.coeffs) {
                    *c ^= mul(f, *p);
                }
                xor_scaled(&mut row.bytes, &pivot.bytes, f);
            }
        }
        rows[next] = pivot;
        pivots.push(col);
        next += 1;
        if next == rows.len() {
            break;
        }
    }
    rows.truncate(next);
    pivots
}

/// Multipliers over the kept rows expressing `target`, or `None` when the
/// target is not in their span.
pub(super) fn multipliers(rows: &[Row], pivots: &[usize], target: &[u8]) -> Option<Vec<u8>> {
    let mut rest = target.to_vec();
    let mut mult = vec![0u8; rows.len()];
    for (i, &col) in pivots.iter().enumerate() {
        let f = rest[col];
        if f != 0 {
            mult[i] ^= f;
            for (c, p) in rest.iter_mut().zip(&rows[i].coeffs) {
                *c ^= mul(f, *p);
            }
        }
    }
    if rest.iter().any(|&v| v != 0) {
        None
    } else {
        Some(mult[..pivots.len()].to_vec())
    }
}

pub(super) fn combine(mult: &[u8], rows: &[Row], len: usize) -> Vec<u8> {
    let mut out = vec![0u8; len];
    for (i, &c) in mult.iter().enumerate() {
        if c != 0 {
            xor_scaled(&mut out, &rows[i].bytes, c);
        }
    }
    out
}

/// Invert a square matrix over GF(256); `None` when singular.
pub(super) fn invert(matrix: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
    let n = matrix.len();
    if matrix.iter().any(|r| r.len() != n) {
        return None;
    }
    let mut work: Vec<Vec<u8>> = matrix
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut r = row.clone();
            r.extend((0..n).map(|j| u8::from(i == j)));
            r
        })
        .collect();
    for col in 0..n {
        let picked = (col..n).find(|&r| work[r][col] != 0)?;
        work.swap(col, picked);
        let ip = inv(work[col][col]);
        if ip != 1 {
            for v in work[col].iter_mut() {
                *v = mul(*v, ip);
            }
        }
        let pivot = work[col].clone();
        for (r, row) in work.iter_mut().enumerate() {
            if r != col && row[col] != 0 {
                let f = row[col];
                for (v, p) in row.iter_mut().zip(&pivot) {
                    *v ^= mul(f, *p);
                }
            }
        }
    }
    Some(work.into_iter().map(|r| r[n..].to_vec()).collect())
}
