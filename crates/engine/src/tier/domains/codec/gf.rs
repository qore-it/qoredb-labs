//! GF(256) arithmetic modulo `0x11d` for the two parity roles.
use std::sync::OnceLock;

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

const T: ([u8; 512], [u8; 256]) = tables();
const EXP: [u8; 512] = T.0;
const LOG: [u8; 256] = T.1;

/// Multiplication by x.
const fn twice(v: u8) -> u8 {
    (v << 1) ^ if v & 0x80 == 0 { 0 } else { 0x1d }
}

/// `j`-fold multiplication of one byte by x, for the `2^j` parity coefficients.
pub(super) const POW2: [[u8; 256]; 4] = {
    let mut all = [[0u8; 256]; 4];
    let mut j = 0;
    while j < 4 {
        let mut i = 0;
        while i < 256 {
            let mut v = i as u8;
            let mut step = 0;
            while step < j {
                v = twice(v);
                step += 1;
            }
            all[j][i] = v;
            i += 1;
        }
        j += 1;
    }
    all
};

const fn log_mul(a: u8, b: u8) -> u8 {
    if a == 0 || b == 0 {
        0
    } else {
        EXP[LOG[a as usize] as usize + LOG[b as usize] as usize]
    }
}

/// Field inverse; `a` must be nonzero.
pub(super) const fn inv(a: u8) -> u8 {
    EXP[255 - LOG[a as usize] as usize]
}

fn build() -> Box<[[u8; 256]; 256]> {
    let mut all = Box::new([[0u8; 256]; 256]);
    for (c, row) in all.iter_mut().enumerate() {
        for (v, o) in row.iter_mut().enumerate() {
            *o = log_mul(c as u8, v as u8);
        }
    }
    all
}

/// Every coefficient's product table, built once per process. A decode touches
/// only its `k * k` rows, so the working set stays in cache.
pub(super) fn all() -> &'static [[u8; 256]; 256] {
    static TABLES: OnceLock<Box<[[u8; 256]; 256]>> = OnceLock::new();
    TABLES.get_or_init(build)
}

pub(super) fn mul(a: u8, b: u8) -> u8 {
    all()[a as usize][b as usize]
}
