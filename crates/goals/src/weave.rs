//! Cross-run selection over four private paths with a common first band.
use crate::weave_space::{self, Mark};
use std::ops::Range;

pub const SHAPES: [&str; 4] = ["Forward", "Weave", "Corrections", "Ties"];
pub const LAYOUTS: [&str; 4] = ["Ticks", "Marks", "Order", "Pruned"];
pub const DEPTHS: [usize; 8] = [1, 2, 4, 8, 16, 32, 64, 128];
pub const PAGE: usize = 4096;
pub const BAND: usize = 9;
pub const KEYS: usize = 16;
pub const PATHS: usize = KEYS * 4;

pub fn location(branch: usize, pos: usize) -> (usize, usize, usize) {
    let slot = (pos - 1) % BAND;
    let group = (pos - 1) / BAND;
    if group == 0 {
        (0, 0, slot)
    } else {
        (group - usize::from(branch != 0), branch, slot)
    }
}

pub fn clocks(shape: &str, key: usize, branch: usize, runs: usize) -> Vec<u32> {
    let n = BAND * (runs + usize::from(branch != 0));
    (1..=n)
        .map(|p| {
            let b = if p <= BAND { 0 } else { branch };
            let stamp = match shape {
                "Forward" => 3 * p,
                "Weave" => 256 * ((p - 1) % BAND) + (p - 1) / BAND,
                "Corrections" if key == 0 && p <= 18 => 500 + p,
                "Corrections" if key == 0 && p == 19 => 2 + b,
                "Corrections" => (149 * p + 53 * key + 29 * b) % 997,
                "Ties" => 5 * ((p + 2 * key + b) % 5),
                _ => panic!("unknown Weave fixture"),
            };
            stamp as u32 * 1_000_003
        })
        .collect()
}

pub fn marks(times: &[u32]) -> Result<Vec<Mark>, String> {
    weave_space::solve(
        &times.iter().copied().map(i64::from).collect::<Vec<_>>(),
        BAND,
    )
}

pub struct Directory {
    pub pointers: Vec<u8>,
    pub bytes: Vec<u8>,
    pub sizes: Vec<usize>,
}

pub fn offset(tail: usize, n: usize) -> usize {
    if tail % PAGE + n > PAGE {
        tail.next_multiple_of(PAGE)
    } else {
        tail
    }
}

pub fn directory(paths: &[Vec<u32>], layout: &str) -> Result<Directory, String> {
    let codec = LAYOUTS
        .iter()
        .position(|&l| l == layout)
        .ok_or("unknown cross-run layout")?;
    if paths.len() != PATHS {
        return Err("incomplete group".into());
    }
    let mut pointers = vec![];
    let mut bytes = vec![];
    let mut sizes = vec![];
    let n = paths[0].len();
    for (i, times) in paths.iter().enumerate() {
        if times.len() != n + usize::from(i % 4 != 0) * BAND
            || times.get(..BAND) != paths[i - i % 4].get(..BAND)
        {
            return Err("invalid common path".into());
        }
        let data = encode(layout, times)?;
        let start = offset(bytes.len(), data.len());
        pointers.extend_from_slice(&(1 + i as u32 / 4).to_le_bytes());
        pointers.push((i % 4) as u8);
        pointers.push(codec as u8);
        pointers.extend_from_slice(&((times.len() / BAND) as u16).to_le_bytes());
        pointers.extend_from_slice(&(start as u32).to_le_bytes());
        pointers.extend_from_slice(&(data.len() as u32).to_le_bytes());
        sizes.push(data.len());
        bytes.resize(start, 0);
        bytes.extend_from_slice(&data);
    }
    bytes.resize(bytes.len().next_multiple_of(PAGE), 0);
    Ok(Directory {
        pointers,
        bytes,
        sizes,
    })
}

pub fn encode(layout: &str, times: &[u32]) -> Result<Vec<u8>, String> {
    if times.is_empty() || !times.len().is_multiple_of(BAND) || times.len() > 65535 {
        return Err("incomplete or oversized bands".into());
    }
    let mut used = vec![false; times.len()];
    if matches!(layout, "Marks" | "Pruned") {
        for m in marks(times)? {
            used[m.position - 1] = true;
        }
    } else {
        used.fill(true);
    }
    let mut data = vec![];
    match layout {
        "Ticks" | "Marks" => {
            for (i, band) in times.as_chunks::<BAND>().0.iter().enumerate() {
                let at = i * BAND;
                let mask = (0..BAND).fold(0u16, |m, j| m | (u16::from(used[at + j]) << j));
                if layout == "Marks" {
                    data.extend_from_slice(&mask.to_le_bytes());
                }
                for (j, t) in band.iter().enumerate() {
                    if used[at + j] {
                        data.extend_from_slice(&t.to_le_bytes());
                    }
                }
            }
        }
        "Order" | "Pruned" => {
            let mut rows: Vec<_> = times
                .iter()
                .enumerate()
                .filter(|(i, _)| used[*i])
                .map(|(i, &t)| (t, (i + 1) as u16))
                .collect();
            rows.sort_unstable();
            data.resize(8 * rows.len(), 0);
            nodes(&rows, &mut data);
        }
        _ => return Err("unknown index layout".into()),
    }
    Ok(data)
}

fn nodes(rows: &[(u32, u16)], bytes: &mut [u8]) -> u16 {
    if rows.is_empty() {
        return u16::MAX;
    }
    let i = rows.len() / 2;
    let (t, pos) = rows[i];
    let lo = nodes(&rows[..i], &mut bytes[..8 * i]);
    let hi = nodes(&rows[i + 1..], &mut bytes[8 * i + 8..]);
    let min = lo.min(hi).min(pos);
    bytes[8 * i..8 * i + 4].copy_from_slice(&t.to_le_bytes());
    bytes[8 * i + 4..8 * i + 6].copy_from_slice(&pos.to_le_bytes());
    bytes[8 * i + 6..8 * i + 8].copy_from_slice(&min.to_le_bytes());
    min
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Probe {
    pub nodes: usize,
    pub pages: u128,
}

impl Probe {
    fn walk(&mut self, data: &[u8], span: Range<usize>, cut: usize, bound: i64) -> Option<usize> {
        if span.is_empty() {
            return None;
        }
        let i = span.start + span.len() / 2;
        let row = &data[i * 8..i * 8 + 8];
        self.nodes += 1;
        self.pages |= 1 << (i * 8 / PAGE);
        let min = u16::from_le_bytes([row[6], row[7]]) as usize;
        if min > cut {
            return None;
        }
        let time = u32::from_le_bytes(row[..4].try_into().unwrap());
        if i64::from(time) <= bound {
            if let Some(hit) = self.walk(data, i + 1..span.end, cut, bound) {
                return Some(hit);
            }
            let pos = u16::from_le_bytes([row[4], row[5]]) as usize;
            if pos <= cut {
                return Some(pos);
            }
        }
        self.walk(data, span.start..i, cut, bound)
    }

    pub fn seek(&mut self, data: &[u8], cut: usize, bound: i64) -> Option<usize> {
        self.walk(data, 0..data.len() / 8, cut, bound)
    }
}

fn linear(
    layout: &str,
    bands: usize,
    mut raw: &[u8],
    cut: usize,
    bound: i64,
) -> Result<Option<usize>, String> {
    let mut best = None;
    for b in 0..bands {
        let mask = if layout == "Marks" {
            let (head, rest) = raw.split_at_checked(2).ok_or("missing slot mask")?;
            raw = rest;
            u16::from_le_bytes(head.try_into().unwrap())
        } else {
            511
        };
        if mask == 0 || mask > 511 {
            return Err("wrong band mask".into());
        }
        for j in 0..BAND {
            if mask >> j & 1 == 0 {
                continue;
            }
            let (head, rest) = raw.split_at_checked(4).ok_or("truncated time vector")?;
            raw = rest;
            let t = i64::from(u32::from_le_bytes(head.try_into().unwrap()));
            let p = b * BAND + j + 1;
            if p <= cut && t <= bound && best.is_none_or(|x| (t, p) > x) {
                best = Some((t, p));
            }
        }
    }
    if !raw.is_empty() {
        return Err("unexpected trailing clocks".into());
    }
    Ok(best.map(|(_, p)| p))
}

pub fn route(
    layout: &str,
    bands: usize,
    entry: &[u8],
    cut: usize,
    bound: i64,
) -> Result<Option<usize>, String> {
    if !(1..=65535 / BAND).contains(&bands) || cut > bands * BAND {
        return Err("outside covered path".into());
    }
    match layout {
        "Ticks" | "Marks" => linear(layout, bands, entry, cut, bound),
        "Order" | "Pruned"
            if entry.len().is_multiple_of(8)
                && entry.len() >= bands * 8
                && entry.len() <= bands * BAND * 8
                && (layout != "Order" || entry.len() == bands * BAND * 8) =>
        {
            let hit = Probe::default().seek(entry, cut, bound);
            if hit == Some(0) {
                return Err("zero position".into());
            }
            Ok(hit)
        }
        _ => Err("invalid authenticated entry".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_lookups_match_all_visible_winners() {
        for shape in SHAPES {
            let paths: Vec<_> = (0..PATHS).map(|i| clocks(shape, i / 4, i % 4, 2)).collect();
            for layout in LAYOUTS {
                let dir = directory(&paths, layout).unwrap();
                for (ix, times) in paths.iter().enumerate() {
                    let p = &dir.pointers[16 * ix..];
                    let at = u32::from_le_bytes(p[8..12].try_into().unwrap()) as usize;
                    let n = dir.sizes[ix];
                    let entry = &dir.bytes[at..at + n];
                    assert!(route(layout, times.len() / 9, &entry[..n - 1], 0, 0).is_err());
                    for cut in 0..=times.len() {
                        for bound in times
                            .iter()
                            .map(|&t| i64::from(t))
                            .chain([i64::MIN, i64::MAX])
                        {
                            let r = route(layout, times.len() / 9, entry, cut, bound).unwrap();
                            let winner = (0..cut)
                                .filter(|&i| i64::from(times[i]) <= bound)
                                .max_by_key(|&i| (times[i], i));
                            let size = if matches!(layout, "Order" | "Ticks") {
                                1
                            } else {
                                9
                            };
                            assert_eq!(r.map(|i| (i - 1) / size), winner.map(|i| i / size));
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn long_vectors_and_page_alignment() {
        let mut paths: Vec<_> = (0..PATHS)
            .map(|i| clocks("Weave", i / 4, i % 4, 128))
            .collect();
        let index = directory(&paths, "Order").unwrap();
        for pointer in index.pointers.as_chunks::<16>().0 {
            assert_eq!(
                u32::from_le_bytes(pointer[8..12].try_into().unwrap()) as usize % PAGE,
                0
            );
        }
        paths[1][1] += 1;
        assert!(directory(&paths, "Ticks").is_err());
        assert_eq!(location(0, 10), (1, 0, 0));
        assert_eq!(location(2, 10), (0, 2, 0));
    }
}
