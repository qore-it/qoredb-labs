//! Independent k-of-n row code: k striped byte rows and two parity rows.
//!
//! Row `j < k` holds every kth byte of the object, zero padded at the tail.
//! Row `k` is the xor of the striped rows and row `k + 1` their weighted
//! sum with the GF(256) weights `1, 2, 4, ...` (multiplication by x, modulus
//! 0x11d). Any k of the k + 2 rows rebuild the object; every subset is
//! checked to be a basis. Nothing here imports the engine or its codec.

/// Multiply by x in GF(256) with the 0x11d reduction polynomial.
pub(super) fn xtime(byte: u8) -> u8 {
    (byte << 1) ^ if byte & 0x80 == 0 { 0 } else { 0x1d }
}

/// Carry-less field multiplication.
pub(super) fn multiply(mut left: u8, mut right: u8) -> u8 {
    let mut product = 0u8;
    for _ in 0..8 {
        if right & 1 != 0 {
            product ^= left;
        }
        left = xtime(left);
        right >>= 1;
    }
    product
}

/// The field inverse of a nonzero byte; the reduction polynomial is irreducible.
pub(super) fn inverse(byte: u8) -> Option<u8> {
    if byte == 0 {
        return None;
    }
    let mut result = 1u8;
    for _ in 0..254 {
        result = multiply(result, byte);
    }
    Some(result)
}

/// The weight of striped row `j` in the second parity row.
pub(super) fn weight(j: usize) -> u8 {
    (0..j).fold(1u8, |value, _| xtime(value))
}

/// Bytes of one row for an object of `length` bytes.
pub(super) fn piece(length: u64, k: usize) -> u64 {
    length.div_ceil(k as u64)
}

/// Row `j < k`: every kth byte from offset `j`, zero padded at the tail.
pub(super) fn stripe(raw: &[u8], k: usize, j: usize) -> Vec<u8> {
    let rows = piece(raw.len() as u64, k) as usize;
    (0..rows)
        .map(|i| raw.get(i * k + j).copied().unwrap_or(0))
        .collect()
}

/// All `k + 2` rows in role order: stripes, xor, weighted sum.
pub(super) fn encode(raw: &[u8], k: usize) -> Vec<Vec<u8>> {
    let mut rows = (0..k).map(|j| stripe(raw, k, j)).collect::<Vec<_>>();
    let rows_of_bytes = piece(raw.len() as u64, k) as usize;
    let mut xor = vec![0u8; rows_of_bytes];
    let mut weighted = vec![0u8; rows_of_bytes];
    for (j, row) in rows.iter().enumerate() {
        let factor = weight(j);
        for i in 0..rows_of_bytes {
            xor[i] ^= row[i];
            weighted[i] ^= multiply(factor, row[i]);
        }
    }
    rows.push(xor);
    rows.push(weighted);
    rows
}

/// The k by k coefficient matrix of `roles` over the striped rows.
fn matrix(roles: &[usize], k: usize) -> Option<Vec<Vec<u8>>> {
    if roles.len() != k {
        return None;
    }
    let mut rows = Vec::with_capacity(k);
    for &role in roles {
        if role >= k + 2 {
            return None;
        }
        rows.push(
            (0..k)
                .map(|j| {
                    if role == k {
                        1
                    } else if role == k + 1 {
                        weight(j)
                    } else {
                        u8::from(role == j)
                    }
                })
                .collect(),
        );
    }
    Some(rows)
}

/// Gauss-Jordan inverse of a square GF(256) matrix, or `None` if singular.
fn invert(mut rows: Vec<Vec<u8>>, k: usize) -> Option<Vec<Vec<u8>>> {
    let mut solution = (0..k)
        .map(|i| (0..k).map(|j| u8::from(i == j)).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    for column in 0..k {
        let pivot = (column..k).find(|&row| rows[row][column] != 0)?;
        rows.swap(column, pivot);
        solution.swap(column, pivot);
        let scale = inverse(rows[column][column])?;
        for value in rows[column].iter_mut().chain(solution[column].iter_mut()) {
            *value = multiply(*value, scale);
        }
        for row in 0..k {
            let factor = rows[row][column];
            if row == column || factor == 0 {
                continue;
            }
            for j in 0..k {
                rows[row][j] ^= multiply(factor, rows[column][j]);
                solution[row][j] ^= multiply(factor, solution[column][j]);
            }
        }
    }
    Some(solution)
}

/// True when every set of k rows out of k + 2 rebuilds the object.
pub(super) fn complete(k: usize) -> bool {
    let n = k + 2;
    (0..1u32 << n)
        .filter(|mask| mask.count_ones() as usize == k)
        .all(|mask| {
            let roles = (0..n).filter(|r| (mask >> r) & 1 == 1).collect::<Vec<_>>();
            matrix(&roles, k)
                .and_then(|square| invert(square, k))
                .is_some()
        })
}

/// Rebuild the control object from any k distinct rows.
///
/// `None` means the rows disagree with the coding, the padding is not zero or
/// the object would exceed its recorded length.
pub(super) fn recover(roles: &[usize], rows: &[&[u8]], k: usize, length: u64) -> Option<Vec<u8>> {
    if roles.len() != k || rows.len() != k || length == 0 {
        return None;
    }
    let mut distinct = roles.to_vec();
    distinct.sort_unstable();
    distinct.dedup();
    if distinct.len() != k {
        return None;
    }
    let width = piece(length, k) as usize;
    if rows.iter().any(|row| row.len() != width) {
        return None;
    }
    let inverse = invert(matrix(roles, k)?, k)?;
    let mut raw = vec![0u8; width * k];
    for i in 0..width {
        for (j, column) in inverse.iter().enumerate() {
            let mut value = 0u8;
            for (source, byte) in column.iter().zip(rows.iter().map(|row| row[i])) {
                value ^= multiply(*source, byte);
            }
            raw[i * k + j] = value;
        }
    }
    let length = usize::try_from(length).ok()?;
    if length > raw.len() || raw[length..].iter().any(|byte| *byte != 0) {
        return None;
    }
    raw.truncate(length);
    Some(raw)
}
