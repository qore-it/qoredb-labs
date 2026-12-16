//! The proof binds this exact range's spans in up to four distinct slot files.
use super::*;

pub(crate) const EXTENT_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const REFERENCE_BYTES: usize = 76;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub(crate) struct ExtentSpan {
    pub id: [u8; 32],
    pub after: u64,
    pub index: usize,
    pub count: usize,
    pub files: usize,
    pub offsets: [usize; 4],
    pub lengths: [usize; 4],
}

impl ExtentSpan {
    pub(crate) fn encode(self) -> [u8; REFERENCE_BYTES] {
        let mut out = [0; REFERENCE_BYTES];
        out[..32].copy_from_slice(&self.id);
        out[32..40].copy_from_slice(&self.after.to_be_bytes());
        out[40] = self.index as u8;
        out[41] = (self.count - 1) as u8;
        out[42] = self.files as u8;
        for (chunk, n) in out[44..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(self.offsets.into_iter().chain(self.lengths))
        {
            chunk.copy_from_slice(&(n as u32).to_be_bytes());
        }
        out
    }

    pub(crate) fn decode(bytes: &[u8], limit: usize, key: u64, len: usize) -> Result<Self> {
        if bytes.len() != REFERENCE_BYTES {
            return Err(Error::Corrupt("invalid extent reference length"));
        }
        let fields = bytes[44..].as_chunks::<4>().0;
        let span = Self {
            id: bytes[..32].try_into().expect("extent digest"),
            after: u64::from_be_bytes(bytes[32..40].try_into().expect("extent base")),
            index: bytes[40] as usize,
            count: bytes[41] as usize + 1,
            files: bytes[42] as usize,
            offsets: std::array::from_fn(|i| u32::from_be_bytes(fields[i]) as usize),
            lengths: std::array::from_fn(|i| u32::from_be_bytes(fields[4 + i]) as usize),
        };
        let h = len.div_ceil(2);
        if bytes[43] != 0
            || span.index >= span.count
            || span.count > limit
            || !(4..=(4 * span.count).min(8)).contains(&span.files)
            || span.after >= key
            || key - span.after <= span.index as u64
            || key - span.after > ((span.index + 1) * crate::partition::MAX_ROWS) as u64
            || span
                .offsets
                .into_iter()
                .zip(span.lengths)
                .any(|(off, total)| {
                    total > EXTENT_BYTES
                        || total < h
                        || off > total - h
                        || (span.index == 0 && off != 0)
                        || (span.index + 1 == span.count && off != total - h)
                })
        {
            return Err(Error::Corrupt("invalid coded extent span"));
        }
        Ok(span)
    }
}

pub(crate) fn extent_layout(after: u64, locs: &mut [Locator]) -> Result<()> {
    let count = locs.len();
    if !(1..=256).contains(&count) {
        return Err(Error::Corrupt("invalid extent range count"));
    }
    let mut sizes = [0usize; 8];
    let mut bytes = 0usize;
    let mut hash = Sha256::new();
    hash.update(b"QoreDB/extent/v1");
    for loc in locs.iter() {
        bytes = bytes
            .checked_add(loc.len())
            .ok_or(Error::Corrupt("extent overflow"))?;
        if (count != 1 && bytes > EXTENT_BYTES)
            || loc.len() == 0
            || loc.len().div_ceil(2) > EXTENT_BYTES
        {
            return Err(Error::Corrupt("extent exceeds size bound"));
        }
        hash.update(loc.digest);
        hash.update(loc.code_slots().map(|s| s as u8));
        for slot in loc.code_slots() {
            sizes[slot] += loc.len().div_ceil(2);
        }
    }
    let id = hash.finalize().into();
    let files = sizes.iter().filter(|v| **v > 0).count();
    let mut pos = [0; 8];
    for (index, loc) in locs.iter_mut().enumerate() {
        let slots = loc.code_slots();
        loc.extent = Some(ExtentSpan {
            id,
            after,
            index,
            count,
            files,
            offsets: slots.map(|s| pos[s]),
            lengths: slots.map(|s| sizes[s]),
        });
        for s in slots {
            pos[s] += loc.len().div_ceil(2);
        }
    }
    Ok(())
}

impl Store {
    /// Attempt private copy-on-write repair of damaged pieces during live scrubs.
    pub fn with_reflink_repair(mut self) -> Result<Self> {
        let tier = self
            .tier
            .as_mut()
            .filter(|tier| tier.coded() && tier.extent_width() != 0)
            .ok_or(Error::Invalid(
                "reflink repair requires grouped coded extents",
            ))?;
        Arc::make_mut(&mut tier.0).reflink_repair = true;
        Ok(self)
    }
}

impl Tier {
    pub(crate) fn reflink_repair(&self) -> bool {
        self.0.reflink_repair
    }

    pub(crate) fn extent_width(&self) -> usize {
        self.0.extent_width
    }
    pub(crate) fn set_extent_width(&mut self, width: usize) {
        self.0 = Arc::new(Handle {
            extent_width: width,
            ..(*self.0).clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn width_bytes_and_each_coordinate_are_bounded() {
        let mut locs: Vec<_> = (0..256u16)
            .map(|i| {
                let mut l = Locator::new(&i.to_be_bytes());
                l.len = EXTENT_BYTES / 256;
                l
            })
            .collect();
        extent_layout(10, &mut locs).unwrap();
        for (i, loc) in locs.iter().enumerate() {
            let span = loc.extent.unwrap();
            assert_eq!((span.index, span.count), (i, 256));
            let bytes = span.encode();
            let parse = |b: &[u8]| ExtentSpan::decode(b, 256, 11 + i as u64, loc.len());
            assert_eq!(span, parse(&bytes).unwrap());
            for n in 0..bytes.len() {
                assert!(parse(&bytes[..n]).is_err());
            }
            for j in [42, 43, 44, 48, 52, 56, 60, 64, 68, 72] {
                let mut changed = bytes;
                changed[j] = 255;
                assert!(parse(&changed).is_err());
            }
        }
        locs[255].len += 1;
        assert!(extent_layout(10, &mut locs).is_err());
        let mut tiny = vec![Locator::new(b"tiny"); 257];
        assert!(extent_layout(0, &mut tiny).is_err());
        assert!(extent_layout(0, &mut []).is_err());
    }
}
