//! Reconstruct a selected range from a fifth row and any one original role.
use super::{Inventory, Path, code, control, ensure, invalid};
use qoredb_goals::{GoalError, canonical::sha256_hex};

fn fifth(raw: &[u8]) -> Vec<u8> {
    raw.chunks(2)
        .map(|pair| {
            let odd = pair.get(1).copied().unwrap_or(0);
            pair[0] ^ code::xtime(code::xtime(odd))
        })
        .collect()
}

fn verify(raw: &[u8], reserve: &[u8]) -> Result<(), GoalError> {
    ensure(
        !raw.is_empty() && reserve.len() == raw.len().div_ceil(2),
        "wrong reserve width",
    )?;
    for ((a, b), row) in [(1, 0), (0, 1), (1, 1), (1, 2)]
        .into_iter()
        .zip(code::encode(raw, 2))
    {
        let inverse =
            code::inverse(code::multiply(4, a) ^ b).ok_or_else(|| invalid("dependent reserve"))?;
        for (i, (&s, r)) in reserve.iter().zip(row).enumerate() {
            let odd = code::multiply(inverse, r ^ code::multiply(a, s));
            let even = s ^ code::multiply(4, odd);
            ensure(
                even == raw[2 * i] && odd == raw.get(2 * i + 1).copied().unwrap_or(0),
                "fifth share reconstruction or padding changed",
            )?;
        }
    }
    Ok(())
}

pub(in crate::bench_domains) fn check_reserve(
    inv: &Inventory,
    root: &Path,
    index: usize,
) -> Result<String, GoalError> {
    let raw = control::object(inv, root, index)?;
    let reserve = fifth(&raw);
    verify(&raw, &reserve)?;
    Ok(sha256_hex(&reserve))
}

#[test]
fn all_companions_include_the_odd_tail_and_refuse_corruption() {
    for len in [1, 2, 511, 512] {
        let data: Vec<u8> = (0..len).map(|i| (i * 131 + 17) as u8).collect();
        let mut spare = fifth(&data);
        verify(&data, &spare).unwrap();
        *spare.last_mut().unwrap() ^= 1;
        assert!(verify(&data, &spare).is_err());
        spare.pop();
        assert!(verify(&data, &spare).is_err());
    }
}
