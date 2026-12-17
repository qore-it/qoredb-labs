use super::*;

pub(super) struct Slice {
    pub lane: usize,
    pub position: usize,
    pub start: usize,
    pub len: usize,
}

/// Contiguous pieces have the same lane lengths as striping.
pub(super) fn slices(base: usize, len: usize, lanes: usize) -> impl Iterator<Item = Slice> {
    let mut at = base;
    (0..lanes).filter_map(move |lane| {
        let position = before(base, lane, lanes);
        let size = before(base + len, lane, lanes) - position;
        let start = at;
        at += size;
        (size != 0).then_some(Slice {
            lane,
            position,
            start,
            len: size,
        })
    })
}

fn pieces(unit: &Unit, slot: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
    unit.routes.iter().filter_map(move |route| {
        let role = route.slots[..4].iter().position(|&s| s == slot)?;
        Some((route.offsets[role], route.loc.len().div_ceil(2)))
    })
}

pub(super) fn encode(
    unit: &Unit,
    slot: usize,
    body: &[u8],
    lanes: usize,
    mode: Option<PackMode>,
) -> Result<Vec<Vec<u8>>> {
    if mode != Some(PackMode::Range) {
        return Ok((0..lanes).map(|l| part(body, l, lanes)).collect());
    }
    let mut out = vec![Vec::new(); lanes];
    let mut at = 0;
    for (base, len) in pieces(unit, slot) {
        if base != at || base + len > body.len() {
            return Err(Error::Corrupt("invalid packed piece extent"));
        }
        for s in slices(base, len, lanes) {
            out[s.lane].extend_from_slice(&body[s.start..s.start + s.len]);
        }
        at += len;
    }
    if at != body.len() {
        return Err(Error::Corrupt("incomplete packed body"));
    }
    Ok(out)
}

pub(super) fn scatter(
    unit: &Unit,
    slot: usize,
    lanes: usize,
    lane: usize,
    bytes: &[u8],
    joined: &mut [u8],
) {
    for (base, len) in pieces(unit, slot) {
        if let Some(s) = slices(base, len, lanes).find(|s| s.lane == lane) {
            joined[s.start..s.start + s.len]
                .copy_from_slice(&bytes[s.position..s.position + s.len]);
        }
    }
}

impl Cells {
    pub(super) fn range_slice(
        &self,
        unit: &Unit,
        slot: usize,
        span: Range<usize>,
        foreground: bool,
    ) -> Result<(Option<Vec<u8>>, u64)> {
        let mut out = Vec::with_capacity(span.len());
        let mut calls = 0;
        for (base, len) in pieces(unit, slot) {
            if base >= span.end {
                break;
            }
            if base + len <= span.start {
                continue;
            }
            for s in slices(base, len, self.lanes) {
                let lower = s.start.max(span.start);
                let upper = (s.start + s.len).min(span.end);
                if lower >= upper {
                    continue;
                }
                let at = s.position + (lower - s.start);
                let (_, Some(bytes)) = self.read(unit, slot, s.lane, at..at + (upper - lower))?
                else {
                    return Ok((None, calls));
                };
                if foreground {
                    self.observe_read(s.lane, bytes.len());
                }
                calls += 1;
                out.extend(bytes);
            }
        }
        if out.len() != span.len() {
            return Err(Error::Corrupt("packed span coverage mismatch"));
        }
        Ok((Some(out), calls))
    }
}

#[test]
fn every_shift_preserves_lane_counts_without_gaps() {
    for lanes in [1, 4, 8] {
        for base in 0..17 {
            for len in 1..35 {
                let mut positions = Vec::new();
                for s in slices(base, len, lanes) {
                    assert_eq!(
                        s.position,
                        (0..base).filter(|i| i % lanes == s.lane).count()
                    );
                    assert_eq!(
                        s.len,
                        (base..base + len).filter(|i| i % lanes == s.lane).count()
                    );
                    positions.extend(s.start..s.start + s.len);
                }
                assert_eq!(positions, (base..base + len).collect::<Vec<_>>());
            }
        }
    }
}
