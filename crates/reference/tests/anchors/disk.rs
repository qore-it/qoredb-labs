//! Fixed test addressing. Checksums detect damage; they do not certify freshness.
use super::page::Link;
use qoredb_goals::canonical::sha256_hex;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
    path::Path,
};

pub(super) type Result<T> = std::result::Result<T, String>;
pub(super) const BUCKETS: u16 = 256;
const SEAL: u64 = 128;
const CELL: u64 = 80;
const DESCRIPTOR: u64 = 64;
const RECORDS: u64 = 1 << 20;
const STRIDE: u64 = 16384 + 4;

pub(super) fn cell(slot: u16, bank: u64) -> u64 {
    SEAL + (2 * u64::from(slot) + bank) * CELL
}

pub(super) fn descriptor(rank: u64) -> u64 {
    cell(BUCKETS, 0) + rank * DESCRIPTOR
}

pub(super) fn location(attempt: u64, slot: u16) -> Result<u64> {
    if attempt == 0 || attempt > 1_000_000 || slot >= BUCKETS {
        return Err("object outside fixture".into());
    }
    Ok(RECORDS + (attempt * u64::from(BUCKETS) + u64::from(slot)) * STRIDE)
}

fn get(raw: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(raw[8 * i..8 * i + 8].try_into().unwrap())
}

fn put(raw: &mut [u8], values: &[u64]) {
    for (dest, word) in raw.as_chunks_mut::<8>().0.iter_mut().zip(values) {
        dest.copy_from_slice(&word.to_le_bytes());
    }
}

fn io(err: std::io::Error) -> String {
    err.to_string()
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Cut {
    pub height: u64,
    pub attempt: u64,
    pub ranks: [u64; 3],
    pub pair: u64,
    pub selection: [u8; 32],
}

impl Cut {
    fn bytes(self) -> [u8; 96] {
        let mut raw = [0; 96];
        put(
            &mut raw,
            &[
                self.height,
                self.attempt,
                self.ranks[0],
                self.ranks[1],
                self.ranks[2],
                self.pair,
            ],
        );
        raw[48..80].copy_from_slice(&self.selection);
        raw
    }

    pub fn binding(self, domain: &[u8; 16]) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(domain);
        hash.update(self.bytes());
        hash.finalize().into()
    }
}

#[derive(Default)]
pub(super) struct Reads {
    pub seals: usize,
    pub cells: usize,
    pub descriptors: usize,
    pub probes: usize,
    pub bytes: usize,
}

pub(super) struct Site {
    pub id: usize,
    pub domain: [u8; 16],
    pub file: File,
}

impl Site {
    pub fn open(path: &Path, id: usize, domain: [u8; 16], fresh: bool) -> Result<Self> {
        let file = OpenOptions::new()
            .create_new(fresh)
            .write(fresh)
            .read(true)
            .open(path.join(id.to_string()))
            .map_err(io)?;
        let s = Self { id, domain, file };
        if fresh {
            s.seal(Cut::default())?;
            s.store(descriptor(0), &[0; 32], 32)?;
            for slot in 0..BUCKETS {
                for side in 0..2 {
                    s.store(cell(slot, side), &[0; 72], 8)?;
                }
            }
            s.sync()?;
        }
        Ok(s)
    }

    pub fn sync(&self) -> Result<()> {
        self.file.sync_all().map_err(io)
    }

    // Slot zero is not a participation rank. Bind a namespace even
    // when no attempt in this term ever reaches a decision.
    pub fn promised(&self) -> Result<u64> {
        Ok(get(&self.checked::<64>(descriptor(0), 32)?, 0))
    }

    pub fn promise(&self, term: u64) -> Result<()> {
        if self.promised()? >= term {
            return Err("reused term".into());
        }
        let mut raw = [0; 32];
        put(&mut raw, &[term]);
        self.store(descriptor(0), &raw, 32)?;
        self.sync()
    }

    fn check(&self, offset: u64, body: &[u8]) -> [u8; 32] {
        let mut hash = Sha256::new();
        hash.update(self.domain);
        hash.update((self.id as u64).to_le_bytes());
        hash.update(offset.to_le_bytes());
        hash.update(body);
        hash.finalize().into()
    }

    fn store(&self, offset: u64, body: &[u8], width: usize) -> Result<()> {
        let tag = self.check(offset, body);
        self.file
            .write_all_at(&[body, &tag[..width]].concat(), offset)
            .map_err(io)
    }

    fn checked<const N: usize>(&self, offset: u64, tag: usize) -> Result<[u8; N]> {
        let mut raw = [0; N];
        self.file.read_exact_at(&mut raw, offset).map_err(io)?;
        let (body, stored) = raw.split_at(N - tag);
        if &self.check(offset, body)[..tag] != stored {
            return Err("damaged slot".into());
        }
        Ok(raw)
    }

    pub fn seal(&self, cut: Cut) -> Result<()> {
        self.store(0, &cut.bytes(), 32)?;
        self.sync()
    }

    pub fn selected(&self) -> Result<Cut> {
        let raw = self.checked::<128>(0, 32)?;
        let cut = Cut {
            height: get(&raw, 0),
            attempt: get(&raw, 1),
            ranks: [get(&raw, 2), get(&raw, 3), get(&raw, 4)],
            pair: get(&raw, 5),
            selection: raw[48..80].try_into().unwrap(),
        };
        if cut != Cut::default()
            && (cut.pair > 7
                || cut.pair.count_ones() != 2
                || cut.pair & (1 << self.id) == 0
                || cut.height > 2 * descriptor_limit()
                || cut
                    .ranks
                    .iter()
                    .any(|&r| r > cut.height || descriptor_limit() < r)
                || cut.ranks.iter().sum::<u64>() != 2 * cut.height)
        {
            return Err("wrong installation".into());
        }
        Ok(cut)
    }

    // Ignore an orphan only after reading the actual descriptor of
    // the rank reused by a later winning proposal. Unknown is not empty.
    pub fn latest(&self, cut: &Cut, slot: u16, work: &mut Reads) -> Result<Option<(u64, Link)>> {
        if slot >= BUCKETS {
            return Err("unknown bucket".into());
        }
        let mut best: Option<(u64, Link)> = None;
        for side in 0..2 {
            work.cells += 1;
            let raw = self.checked::<80>(cell(slot, side), 8)?;
            let rank = get(&raw, 0);
            if rank == 0 {
                if raw[..72] != [0; 72] {
                    return Err("bad empty".into());
                }
                continue;
            }
            if rank > cut.ranks[self.id] + 1 {
                return Err("rank beyond next reservation".into());
            }
            if rank > cut.ranks[self.id] {
                continue;
            }
            work.descriptors += 1;
            let desc = self.checked::<64>(descriptor(rank), 32)?;
            if get(&desc, 0) != rank || get(&desc, 1) > cut.height {
                return Err("wrong descriptor".into());
            }
            if raw[..24] != desc[..24] {
                continue;
            }
            let digest = raw[40..72]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>();
            let link = Link {
                slot,
                height: get(&raw, 1),
                attempt: get(&raw, 2),
                rank: get(&raw, 3),
                through: get(&raw, 4),
                digest,
            };
            if best
                .as_ref()
                .is_none_or(|(_, old)| link.height > old.height)
            {
                best = Some((side, link));
            }
        }
        Ok(best)
    }

    pub fn reserve(&self, cut: &Cut, link: &Link, bytes: &[u8], work: &mut Reads) -> Result<()> {
        if link.height != cut.height + 1
            || link.digest != sha256_hex(bytes)
            || bytes.len() as u64 > STRIDE - 4
        {
            return Err("bad reservation".into());
        }
        let target = self
            .latest(cut, link.slot, work)?
            .map_or(0, |(side, _)| side ^ 1);
        let rank = cut.ranks[self.id] + 1;
        if descriptor(rank) + DESCRIPTOR > RECORDS {
            return Err("descriptor capacity".into());
        }
        let addr = location(link.attempt, link.slot)?;
        let mut len = [0u8; 4];
        if addr < self.file.metadata().map_err(io)?.len() {
            self.file.read_exact_at(&mut len, addr).map_err(io)?;
            if len != [0; 4] {
                return Err("reused attempt address".into());
            }
        }
        self.file
            .write_all_at(&(bytes.len() as u32).to_le_bytes(), addr)
            .map_err(io)?;
        self.file.write_all_at(bytes, addr + 4).map_err(io)?;
        let mut raw = [0; 72];
        put(
            &mut raw,
            &[rank, link.height, link.attempt, link.rank, link.through],
        );
        raw[40..].copy_from_slice(&Sha256::digest(bytes));
        self.store(cell(link.slot, target), &raw, 8)
    }

    pub fn close_draft(&self, cut: &Cut, attempt: u64) -> Result<()> {
        let rank = cut.ranks[self.id] + 1;
        let mut raw = [0; 32];
        put(&mut raw, &[rank, cut.height + 1, attempt]);
        self.store(descriptor(rank), &raw, 32)?;
        self.sync()
    }

    pub fn body(&self, link: &Link, work: &mut Reads) -> Result<Vec<u8>> {
        let addr = location(link.attempt, link.slot)?;
        work.probes += 1;
        let mut raw = [0; 4];
        self.file.read_exact_at(&mut raw, addr).map_err(io)?;
        let len = u32::from_le_bytes(raw) as usize;
        if len == 0 || len > 16384 {
            return Err("unavailable object".into());
        }
        let mut bytes = vec![0; len];
        self.file.read_exact_at(&mut bytes, addr + 4).map_err(io)?;
        work.bytes += len;
        if sha256_hex(&bytes) != link.digest {
            return Err("wrong object".into());
        }
        Ok(bytes)
    }
}

fn descriptor_limit() -> u64 {
    (RECORDS - cell(BUCKETS, 0)) / DESCRIPTOR - 1
}
