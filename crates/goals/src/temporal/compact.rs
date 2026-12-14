//! Exact event deltas versus switching thresholds, using the same physical bands.
use super::{
    Fact, KEYS, Result, STARS,
    index::{self, Index, word},
    ordinal, original, switches,
};
use crate::edge::VIEWS;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Codec {
    Ticks,
    Steps,
}

pub const WIDTHS: [usize; 4] = [1, 2, 4, 8];
pub const CODECS: [Codec; 2] = [Codec::Ticks, Codec::Steps];

impl Codec {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ticks => "Ticks",
            Self::Steps => "Steps",
        }
    }
    pub fn lookup(self, largest: usize, width: usize) -> usize {
        match self {
            Self::Ticks => 16 + 18 * width,
            Self::Steps => 20 + largest + (largest - 1) * width,
        }
    }
}

fn relabel(t: i64, width: usize) -> i64 {
    if width == 1 || t < 0 {
        return t;
    }
    let shift = match width {
        2 => 9,
        4 => 24,
        8 => 55,
        _ => unreachable!(),
    };
    (t << shift) + t * t
}

pub fn history(shape: &str, width: usize) -> Result<Vec<Fact>> {
    if !WIDTHS.contains(&width) || !super::SHAPES.contains(&shape) {
        return Err("invalid compact profile".into());
    }
    let mut facts = original(shape);
    for v in &mut facts {
        v.effective = relabel(v.effective, width);
    }
    Ok(facts)
}

fn append(out: &mut Vec<u8>, value: i64, base: i64, w: usize) -> Result<()> {
    let offset =
        u64::try_from(i128::from(value) - i128::from(base)).map_err(|_| "clock precedes origin")?;
    let bytes = offset.to_le_bytes();
    if bytes[w..].iter().any(|&b| b != 0) {
        return Err("clock does not fit compact width".into());
    }
    out.extend_from_slice(&bytes[..w]);
    Ok(())
}

fn value(raw: &[u8], origin: i64) -> Result<i64> {
    let mut buffer = [0u8; 8];
    buffer[..raw.len()].copy_from_slice(raw);
    origin
        .checked_add_unsigned(u64::from_le_bytes(buffer))
        .ok_or("timestamp overflow".into())
}

pub fn make(facts: &[Fact], shape: &str, codec: Codec, w: usize) -> Result<Index> {
    if !WIDTHS.contains(&w) || facts.len() != STARS * VIEWS {
        return Err("invalid compact directory".into());
    }
    let mut index = index::pack(facts, false, |k, longest| {
        let rows = facts.iter().skip(k).step_by(KEYS);
        let base = rows.clone().map(|v| v.effective).min().ok_or("no clock")?;
        let mut result = facts[k].key.to_le_bytes().to_vec();
        for band in 0..4 {
            result.push(ordinal(shape, "Log", k, band) as u8);
        }
        result.extend_from_slice(&base.to_le_bytes());
        match codec {
            Codec::Ticks => {
                for v in rows {
                    append(&mut result, v.effective, base, w)?;
                }
                *longest = 18;
            }
            Codec::Steps => {
                result.extend_from_slice(&[0, 0, 0, w as u8]);
                for branch in 0..3 {
                    let steps = switches(facts, k, branch)?;
                    *longest = (*longest).max(steps.len());
                    result[16 + branch] = steps.len() as u8;
                    for (i, s) in steps.iter().enumerate() {
                        if i != 0 {
                            append(&mut result, s.from, base, w)?;
                        }
                        result.push(s.through as u8);
                    }
                }
            }
        }
        Ok(result)
    })?;
    let mut packed = 0u32;
    for pointer in index.pointers.as_chunks_mut::<16>().0 {
        pointer[12..].copy_from_slice(&packed.to_le_bytes());
        packed += word(pointer, 8);
    }
    Ok(index)
}

pub fn anchor(
    index: &Index,
    feed: &[u8],
    root: index::Hash,
    id: index::Hash,
    codec: Codec,
    w: usize,
) -> Vec<u8> {
    let mut head = index::anchor(index, feed, root, id, 4);
    head[28] = if codec == Codec::Ticks { 1 } else { 2 };
    head[29] = w as u8;
    let hash = crate::edge::digest(b"temporal-coverage", &[&head[..96], &head[128..]]);
    head[96..128].copy_from_slice(&hash);
    head
}

pub fn resident(anchor: &[u8], bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![];
    for entry in anchor[128..128 + 16 * KEYS].as_chunks::<16>().0 {
        let a = word(entry, 4) as usize;
        let n = word(entry, 8) as usize;
        if word(entry, 12) as usize != out.len() {
            return Err("incorrect packed offset".into());
        }
        out.extend_from_slice(bytes.get(a..a + n).ok_or("bad compact key")?);
    }
    Ok(out)
}

pub(super) enum Prediction {
    Position(Option<u16>),
    Band(bool),
}

pub(super) fn resolve(
    codec: Codec,
    w: usize,
    row: &[u8],
    branch: u8,
    cut: u16,
    bound: i64,
) -> Result<Prediction> {
    if !WIDTHS.contains(&w) || row.len() < 20 || branch >= 3 || cut > 18 {
        return Err("invalid temporal entry".into());
    }
    let origin = i64::from_le_bytes(row[8..16].try_into().unwrap());
    match codec {
        Codec::Ticks => {
            if row.len() != 16 + 36 * w {
                return Err("incorrect event vector".into());
            }
            let mut winner = None;
            for i in 0..usize::from(cut) {
                let offset = if i < 9 { i } else { i + 9 * branch as usize };
                let start = 16 + offset * w;
                let t = value(&row[start..start + w], origin)?;
                if t <= bound && winner.is_none_or(|v| (t, i) > v) {
                    winner = Some((t, i));
                }
            }
            Ok(Prediction::Position(winner.map(|(_, i)| i as u16 + 1)))
        }
        Codec::Steps => {
            if row[19] != w as u8 || row[16..19].iter().any(|&n| !(1..=19).contains(&n)) {
                return Err("wrong switching code".into());
            }
            let length = |n: u8| 1 + (n as usize - 1) * (1 + w);
            if 20 + row[16..19].iter().copied().map(length).sum::<usize>() != row.len() {
                return Err("incorrect step vector".into());
            }
            let j = usize::from(branch);
            let at = 20 + row[16..16 + j].iter().copied().map(length).sum::<usize>();
            let mut code = row[at];
            for step in row[at + 1..at + length(row[16 + j])].chunks_exact(w + 1) {
                if value(&step[..w], origin)? > bound {
                    break;
                }
                code = step[w];
            }
            if code > 9 {
                return Err("bad switching threshold".into());
            }
            Ok(Prediction::Band(cut > 9 + u16::from(code)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_span_and_truncation() {
        let mut delta = vec![];
        append(&mut delta, i64::MAX, i64::MIN, 8).unwrap();
        assert_eq!(value(&delta, i64::MIN).unwrap(), i64::MAX);
        assert!(value(&delta, 0).is_err());
        assert!(append(&mut delta, 1, 2, 8).is_err());
        assert!(append(&mut delta, 256, 0, 1).is_err());
    }
    #[test]
    fn one_clock_width_per_verified_record() {
        let f = history("Corrections", 8).unwrap();
        for codec in CODECS {
            assert!(make(&f, "Corrections", codec, 4).is_err());
            let index = make(&f, "Corrections", codec, 8).unwrap();
            let key = &index.bytes[..index.sizes[0]];
            assert!(resolve(codec, 8, key, 0, 18, 0).is_ok());
            assert!(resolve(codec, 8, &key[..key.len() - 1], 0, 18, 0).is_err());
            assert!(resolve(codec, 4, key, 0, 18, 0).is_err());
            assert!(resolve(codec, 8, key, 3, 18, 0).is_err());
        }
    }
}
