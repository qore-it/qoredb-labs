//! Dictionary of exact bit masks and time residuals over the same visible ordinal.
use super::*;

fn intern<T: Eq>(set: &mut Vec<T>, item: T) -> u8 {
    if let Some(i) = set.iter().position(|x| *x == item) {
        return i as u8;
    }
    set.push(item);
    (set.len() - 1) as u8
}

pub(super) fn encode(rows: &[Row]) -> Option<Vec<u8>> {
    let writes = rows
        .iter()
        .filter(|(_, d)| d.verdict == Verdict::Committed)
        .flat_map(|(t, _)| &t.writes)
        .collect::<Vec<_>>();
    let min = writes.iter().map(|w| w.time).min()?;
    let max = writes.iter().map(|w| w.time).max()?;
    let span = max - min + 1;
    if span > 32 {
        return None;
    }
    let n = writes.len() / 64;
    if n == 0 || n > 96 || n * 64 != writes.len() {
        return None;
    }
    let mut out = (min as i32).to_le_bytes().to_vec();
    out.extend([span as u8, 0, 0]);
    let mut keys = vec![];
    let mut times = vec![];
    for j in 0..n {
        let column = writes[j..].iter().step_by(n);
        let lo = column.clone().map(|w| w.key).min()?;
        let hi = column.clone().map(|w| w.key).max()?;
        let base = writes[j].time;
        let mut bits = 0u64;
        let mut offsets = [0u8; 64];
        for (c, w) in column.enumerate() {
            if w.key != lo {
                if w.key != hi {
                    return None;
                }
                bits |= 1 << c;
            }
            offsets[c] = (w.time - base).rem_euclid(span) as u8;
        }
        out.extend([
            lo,
            hi,
            intern(&mut keys, bits),
            (base - min) as u8,
            intern(&mut times, offsets),
        ]);
    }
    out[5] = keys.len() as u8;
    out[6] = times.len() as u8;
    for bits in keys {
        out.extend(bits.to_le_bytes());
    }
    for pattern in times {
        out.extend(pattern);
    }
    Some(out)
}

// Only the private encoder supplies these slices.
pub(super) fn select(
    bytes: &[u8],
    key: u8,
    first: usize,
    cut: usize,
    widths: &[usize; 24],
    mut consider: impl FnMut(usize, usize, i64),
) {
    let min = i32::from_le_bytes(bytes[..4].try_into().expect("time base")) as i64;
    let span = bytes[4];
    let n = widths.iter().sum::<usize>();
    let (fields, tail) = bytes[7..].split_at(5 * n);
    let (masks, times) = tail.split_at(8 * bytes[5] as usize);
    let mut cols = fields.as_chunks::<5>().0.iter();
    for (pos, &width) in widths.iter().enumerate() {
        for ordinal in 0..width {
            let &[lo, hi, mask, base, pattern] = cols.next().expect("verified width");
            if key != lo && key != hi {
                continue;
            }
            let start = first + pos + 1;
            if start > cut {
                continue;
            }
            let at = 8 * mask as usize;
            let bits = u64::from_le_bytes(masks[at..at + 8].try_into().expect("key mask"));
            let mut present = if key == lo { !bits } else { bits };
            let eligible = ((cut - start) / 24 + 1).min(64);
            present &= u64::MAX >> (64 - eligible);
            while present != 0 {
                let c = present.trailing_zeros() as usize;
                let time = (base + times[64 * pattern as usize + c]) % span;
                consider(start + c * 24, ordinal, min + i64::from(time));
                present &= present - 1;
            }
        }
    }
}
