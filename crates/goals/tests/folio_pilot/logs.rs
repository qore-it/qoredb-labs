//! Directed natural-log intervals shared by the static pilot and run mapper.
pub const SCALE: u128 = 1 << 56;

// Floor every term of 2 atanh(y), y=(a-b)/(a+b) <= 1/3.
// In scaled units the squared ratio loses <2, each power <3
// (next error <= 1 + 2/3 + previous/9), each quotient <4.
// The omitted tail costs <1 unit. Thus 2*24*4+1 < 200.
fn unit_ln(a: u128, b: u128) -> i128 {
    assert!(b <= a && a <= 2 * b);
    let y = (a - b) * SCALE / (a + b);
    let square = y * y / SCALE;
    let mut power = y;
    let mut sum = 0;
    for i in 0..24 {
        sum += power / (2 * i + 1);
        power = power * square / SCALE;
    }
    (2 * sum) as i128
}

pub fn ln(n: u128) -> (i128, i128) {
    let shift = n.ilog2();
    let lo = i128::from(shift) * unit_ln(2, 1) + unit_ln(n, 1 << shift);
    (lo, lo + 200 * (1 + i128::from(shift)))
}
