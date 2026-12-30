use super::{
    geometry::{self, Layout, N, RECEIPT},
    packing::{self, Receipt, Source},
    route::{self, Entries, RUNS},
    sector::{self, Page, Reader, Seal},
};
use std::{fs, path::Path};

pub const LAYOUT: Layout = Layout {
    split: true,
    cyclic: true,
};
pub type Seals = Vec<[Seal; N]>;
pub type Result<T> = std::result::Result<T, String>;

// Put base and delta in different positions of the same three-symbol
// rotation. The lost pair can then remove both copies of at most one.
fn slot(address: usize, run: u8) -> usize {
    address / 3 * 3 + (address % 3 + usize::from(run != 0)) % 3
}

pub fn split(src: &Source) -> (Entries, Vec<Vec<Page>>) {
    let mut by_position = vec![];
    let mut tables = vec![vec![[0; 512]; LAYOUT.buckets(true)]; RUNS as usize];
    for (id, page) in src.receipts.iter().enumerate() {
        for row in page.as_chunks::<128>().0.iter().filter(|r| r[0] != 0) {
            let (key, run) = route::entry(row);
            by_position.push((ordinal(row), key, run));
            let block = &mut tables[run as usize][slot(id, run)];
            *block
                .as_chunks_mut::<128>()
                .0
                .iter_mut()
                .find(|v| v[0] == 0)
                .unwrap() = *row;
        }
    }
    by_position.sort_unstable();
    assert!(by_position.iter().map(|r| r.0).eq(1..=51));
    let entries = by_position
        .into_iter()
        .map(|(_, key, run)| (key, run))
        .collect();
    (entries, tables)
}

pub fn store(dir: &Path, src: &Source, tables: &[Vec<Page>]) -> Seals {
    tables
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let run = dir.join(i.to_string());
            fs::create_dir(&run).unwrap();
            let bytes = if i == 0 {
                LAYOUT.encode(&src.points, t)
            } else {
                LAYOUT.encode_receipts(t)
            };
            std::array::from_fn(|z| sector::write(&run, z, &bytes[z]))
        })
        .collect()
}

pub struct Bank {
    files: Vec<[Option<Reader>; N]>,
    mask: u16,
    pub verified: usize,
}

impl Bank {
    pub fn open(dir: &Path, seals: &Seals, mask: u16) -> Result<Self> {
        if seals.len() != RUNS as usize || mask.count_ones() < 14 {
            return Err("missing run or helpers".into());
        }
        let mut files = vec![];
        let mut verified = 0;
        for (i, group) in seals.iter().enumerate() {
            let run = dir.join(i.to_string());
            let mut row = std::array::from_fn(|_| None);
            for (z, s) in group.iter().enumerate() {
                if s.count
                    != if i == 0 {
                        LAYOUT.per_zone()
                    } else {
                        LAYOUT.per_zone() - LAYOUT.receipt_base()
                    }
                {
                    return Err("wrong sealed length".into());
                }
                if mask & (1 << z) != 0 {
                    row[z] = Some(Reader::open(&run, z, s)?);
                    verified += s.count * 512;
                }
            }
            files.push(row);
        }
        Ok(Self {
            files,
            mask,
            verified,
        })
    }

    // Verification is separate from opening. Re-encode from checked
    // ordered input and compare all copies, including unused slots.
    pub fn verify(&self, src: &Source) -> Result<usize> {
        let (_, tables) = split(src);
        let mut read = 0;
        for (i, table) in tables.iter().enumerate() {
            let expected = if i == 0 {
                LAYOUT.encode(&src.points, table)
            } else {
                LAYOUT.encode_receipts(table)
            };
            for (z, v) in expected.iter().enumerate() {
                let reader = self.files[i][z].as_ref().ok_or("unverified role")?;
                for (offset, want) in v.iter().enumerate() {
                    if reader.read(offset)? != *want {
                        return Err("incomplete input coverage".into());
                    }
                    read += 512;
                }
            }
        }
        Ok(read)
    }

    pub fn read(&self, run: u8, index: usize, lane: usize, work: &mut usize) -> Result<Page> {
        let skip = if run == 0 { 0 } else { LAYOUT.receipt_base() };
        LAYOUT.read(index, lane, self.mask, |z, off| {
            let file = self
                .files
                .get(run as usize)
                .and_then(|r| r[z].as_ref())
                .ok_or("lost role")?;
            let raw = file.read(off.checked_sub(skip).ok_or("wrong plane")?)?;
            *work += 1;
            Ok(raw)
        })
    }

    pub fn page(&self, run: u8, id: &str, seed: u32, work: &mut usize) -> Result<Page> {
        let index = packing::bucket(id, seed, LAYOUT.buckets(true));
        self.read(run, slot(index, run), RECEIPT, work)
    }

    pub fn live(&self) -> Result<()> {
        for f in self.files.iter().flatten().flatten() {
            f.live()?;
        }
        Ok(())
    }
}

pub fn sectors(mask: u16, run: u8, id: &str, seed: u32) -> usize {
    let index = packing::bucket(id, seed, LAYOUT.buckets(true));
    let mut n = 0;
    LAYOUT
        .read(slot(index, run), RECEIPT, mask, |z, _| {
            assert_ne!(mask & (1 << z), 0);
            n += 1;
            Ok([0; 512])
        })
        .unwrap();
    n
}

pub fn compare_pairs() -> (usize, usize) {
    let mut peak = 0;
    let mut aligned = 0;
    for (a, b) in geometry::pairs() {
        let mask = geometry::survivor_mask(a, b);
        let mut hardest = 0;
        for i in 0..LAYOUT.buckets(true) {
            let mut total = 0;
            for r in 0..2 {
                LAYOUT
                    .read(slot(i, r), RECEIPT, mask, |z, _| {
                        assert_ne!(mask & (1 << z), 0);
                        total += 1;
                        Ok([0; 512])
                    })
                    .unwrap();
                if r == 0 {
                    aligned = aligned.max(2 * total);
                }
            }
            hardest = hardest.max(total);
        }
        assert_eq!(hardest, if geometry::class_of(a, b) == 4 { 4 } else { 2 });
        peak = peak.max(hardest);
    }
    assert_eq!((peak, aligned), (4, 6));
    (peak, aligned)
}

pub fn ordinal(b: &Receipt) -> u64 {
    u64::from_le_bytes(b[119..127].try_into().unwrap())
}
