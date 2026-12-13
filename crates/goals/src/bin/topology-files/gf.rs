//! GF(256), modulus 0x11d, one element per byte offset.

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

pub fn mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + LOG[b as usize] as usize]
    }
}

pub fn square(a: u8) -> u8 {
    mul(a, a)
}

pub fn inv(a: u8) -> u8 {
    debug_assert!(a != 0, "inverse of zero");
    EXP[255 - LOG[a as usize] as usize]
}

/// `dst ^= c * src` byte-wise.
pub fn xor_scaled(dst: &mut [u8], src: &[u8], c: u8) {
    if c == 0 {
        return;
    }
    for (d, s) in dst.iter_mut().zip(src) {
        *d ^= mul(c, *s);
    }
}

/// Reduced row echelon form over the first `cols` columns, applying the same
/// row operations to `track`. Returns each pivot column, one per leading row.
pub fn rref(a: &mut [Vec<u8>], cols: usize, track: &mut [Vec<u8>]) -> Vec<usize> {
    let n = a.len();
    let mut pivots = Vec::new();
    let mut row = 0;
    for col in 0..cols {
        let Some(picked) = (row..n).find(|&i| a[i][col] != 0) else {
            continue;
        };
        a.swap(row, picked);
        track.swap(row, picked);
        let ip = inv(a[row][col]);
        if ip != 1 {
            for v in a[row].iter_mut() {
                *v = mul(*v, ip);
            }
            for v in track[row].iter_mut() {
                *v = mul(*v, ip);
            }
        }
        let pivot = a[row].clone();
        let ops = track[row].clone();
        for (i, line) in a.iter_mut().enumerate() {
            if i == row {
                continue;
            }
            let f = line[col];
            if f != 0 {
                for (v, p) in line.iter_mut().zip(&pivot) {
                    *v ^= mul(f, *p);
                }
                for (v, p) in track[i].iter_mut().zip(&ops) {
                    *v ^= mul(f, *p);
                }
            }
        }
        pivots.push(col);
        row += 1;
        if row == n {
            break;
        }
    }
    pivots
}

pub fn rank(rows: &[Vec<u8>], cols: usize) -> usize {
    let mut a = rows.to_vec();
    let n = a.len();
    let mut pivots = 0;
    let mut row = 0;
    for col in 0..cols {
        let Some(picked) = (row..n).find(|&i| a[i][col] != 0) else {
            continue;
        };
        a.swap(row, picked);
        let ip = inv(a[row][col]);
        for v in a[row].iter_mut() {
            *v = mul(*v, ip);
        }
        let pivot = a[row].clone();
        for line in a.iter_mut().skip(row + 1) {
            let f = line[col];
            if f != 0 {
                for (v, p) in line.iter_mut().zip(&pivot) {
                    *v ^= mul(f, *p);
                }
            }
        }
        pivots += 1;
        row += 1;
        if row == n {
            break;
        }
    }
    pivots
}

/// Basis of `{x : matrix * x = 0}` over GF(256).
pub fn nullspace(matrix: &[Vec<u8>], cols: usize) -> Vec<Vec<u8>> {
    let mut a = matrix.to_vec();
    let n = a.len();
    let mut pivots = Vec::new();
    let mut row = 0;
    for col in 0..cols {
        let Some(picked) = (row..n).find(|&i| a[i][col] != 0) else {
            continue;
        };
        a.swap(row, picked);
        let ip = inv(a[row][col]);
        if ip != 1 {
            for v in a[row].iter_mut() {
                *v = mul(*v, ip);
            }
        }
        let pivot = a[row].clone();
        for (index, line) in a.iter_mut().enumerate() {
            if index == row {
                continue;
            }
            let f = line[col];
            if f != 0 {
                for (v, p) in line.iter_mut().zip(&pivot) {
                    *v ^= mul(f, *p);
                }
            }
        }
        pivots.push(col);
        row += 1;
        if row == n {
            break;
        }
    }
    let mut free = Vec::new();
    for col in 0..cols {
        if !pivots.contains(&col) {
            free.push(col);
        }
    }
    let mut basis = Vec::with_capacity(free.len());
    for free_col in free {
        let mut vector = vec![0u8; cols];
        vector[free_col] = 1;
        for (index, &col) in pivots.iter().enumerate() {
            vector[col] = a[index][free_col];
        }
        basis.push(vector);
    }
    basis
}

/// Invert a square matrix over GF(256); `None` when singular.
pub fn invert(matrix: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
    let n = matrix.len();
    if n == 0 || matrix.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut work: Vec<Vec<u8>> = matrix
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut line = row.clone();
            line.extend((0..n).map(|j| u8::from(i == j)));
            line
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
        for (index, row) in work.iter_mut().enumerate() {
            if index == col {
                continue;
            }
            let f = row[col];
            if f != 0 {
                for (v, p) in row.iter_mut().zip(&pivot) {
                    *v ^= mul(f, *p);
                }
            }
        }
    }
    Some(work.into_iter().map(|row| row[n..].to_vec()).collect())
}
