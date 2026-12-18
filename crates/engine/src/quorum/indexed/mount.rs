//! A read-only mount needs a selected root and live, checked custodians.
use super::*;
use crate::{handoff::branches::Document, tier::domains::codec};
use sha2::{Digest, Sha256};
use std::fs::File;

pub(super) mod custody;
mod root;
pub use custody::Owner;
#[cfg(test)]
mod tests;

type Hash = [u8; 32];
fn sum(raw: &[u8]) -> Hash {
    Sha256::digest(raw).into()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Selection {
    anchor: Anchor,
    epoch: u64,
    k: usize,
    digest: Hash,
}

/// The externally trusted selection is not recovered from these files.
pub struct Bundle {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub selection: Selection,
}

struct Row {
    id: u64,
    start: usize,
    len: usize,
    stamp: Hash,
    verdict: Verdict,
    keys: Vec<(u8, i64)>,
}

pub struct Directory {
    selection: Selection,
    complete: Hash,
    holders: Vec<Hash>,
    pages: Vec<Hash>,
    stripes: Vec<Hash>,
    rows: Vec<Row>,
}

impl Reader {
    /// One to four data pages per stripe. A single data page uses triple mirroring.
    pub fn protect(&self, k: usize, epoch: u64) -> Result<Bundle> {
        if !(1..=4).contains(&k) || epoch == 0 {
            return Err(Failure::Invalid);
        }
        self.verify()?;
        let raw = reader::read(&self.file, 0, self.anchor.bytes as usize)?;
        let mut rows = vec![];
        for section in &self.sections {
            let at = section.offset as usize;
            let (header, rest) = raw[at..].split_at(PAGE);
            require(
                hash(header) == section.page_sha256
                    && hash(&rest[..section.index.body_bytes]) == section.index.body_sha256,
            )?;
            for (i, Entry(id, start, len, digest, verdict)) in
                section.index.requests.iter().enumerate()
            {
                let bytes = &rest[*start..start + len];
                require(hash(bytes) == *digest)?;
                let t: tx::Input = serde_json::from_slice(bytes).map_err(|_| Failure::Corrupt)?;
                let mut keys = vec![];
                if *verdict == Verdict::Committed {
                    for (j, w) in t.writes.iter().enumerate() {
                        require(
                            section
                                .index
                                .keys
                                .contains(&Key(w.key, w.time, i, j as u16)),
                        )?;
                        keys.push((w.key, w.time));
                    }
                }
                require(
                    t.id == *id
                        && keys.len() == section.index.keys.iter().filter(|r| r.2 == i).count(),
                )?;
                rows.push(Row {
                    id: *id,
                    start: at + PAGE + start,
                    len: *len,
                    stamp: sum(bytes),
                    verdict: *verdict,
                    keys,
                });
            }
        }
        let mut packs = vec![vec![]; k + 2];
        let mut stripes = vec![];
        for chunk in raw.chunks(k * PAGE) {
            let mut transposed = vec![0; k * PAGE];
            for (i, &b) in chunk.iter().enumerate() {
                transposed[(i % PAGE) * k + i / PAGE] = b;
            }
            stripes.push(sum(&transposed));
            for (role, pack) in packs.iter_mut().enumerate() {
                if k == 1 {
                    pack.extend_from_slice(chunk);
                } else {
                    pack.extend(codec::encode(k, role, &transposed));
                }
            }
        }
        let mut book = Directory {
            selection: Selection {
                anchor: self.anchor.clone(),
                epoch,
                k,
                digest: [0; 32],
            },
            complete: sum(&raw),
            holders: packs.iter().map(|p| sum(p)).collect(),
            pages: raw.as_chunks::<PAGE>().0.iter().map(|p| sum(p)).collect(),
            stripes,
            rows,
        };
        let root = book.encode()?;
        book.selection.digest = sum(&root);
        Ok(Bundle {
            root,
            packs,
            selection: book.selection,
        })
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub pages: u64,
    pub decoded: u64,
    pub physical: u64,
    pub roles: [u64; 6],
}

pub struct Mount<'a> {
    book: Directory,
    holders: Vec<&'a Owner>,
    work: Work,
}

impl Mount<'_> {
    pub fn take_work(&mut self) -> Work {
        std::mem::take(&mut self.work)
    }
    pub fn tip(&self) -> &Head {
        &self.book.selection.anchor.tip
    }

    fn check(&self, through: u64) -> Result<()> {
        if through > self.tip().slot {
            return Err(Failure::Stale);
        }
        for owner in &self.holders {
            owner.check()?;
        }
        Ok(())
    }

    fn page(&mut self, number: usize) -> Result<Vec<u8>> {
        let k = self.book.selection.k;
        let stripe = number / k;
        let lane = number % k;
        let offset = (stripe * PAGE) as u64;
        let mut fetch = |owner: &Owner| -> Result<Vec<u8>> {
            self.work.roles[owner.role] += 1;
            self.work.physical += 1;
            reader::read(&owner.file, offset, PAGE)
        };
        let bytes = if let Some(o) = self.holders.iter().find(|o| k == 1 || o.role == lane) {
            fetch(o)?
        } else {
            let mut parts = vec![];
            for owner in self.holders.iter().take(k) {
                parts.push((owner.role, fetch(owner)?));
            }
            let refs = parts
                .iter()
                .map(|(r, bytes)| (*r, bytes.as_slice()))
                .collect::<Vec<_>>();
            let full = codec::decode(k, &refs, 0..PAGE * k, PAGE * k, &self.book.stripes[stripe])
                .ok_or(Failure::Corrupt)?;
            self.work.decoded += 1;
            full.into_iter().skip(lane).step_by(k).collect()
        };
        self.work.pages += 1;
        require(sum(&bytes) == self.book.pages[number])?;
        Ok(bytes)
    }

    fn input(&mut self, i: usize) -> Result<tx::Input> {
        let row = &self.book.rows[i];
        let (start, end) = (row.start, row.start + row.len);
        let mut raw = Vec::with_capacity(row.len);
        for p in start / PAGE..end.div_ceil(PAGE) {
            let page = self.page(p)?;
            raw.extend_from_slice(
                &page[start.saturating_sub(p * PAGE)..(end - p * PAGE).min(PAGE)],
            );
        }
        let row = &self.book.rows[i];
        require(sum(&raw) == row.stamp)?;
        let t: tx::Input = serde_json::from_slice(&raw).map_err(|_| Failure::Corrupt)?;
        require(t.id == row.id)?;
        Ok(t)
    }

    pub fn point(&mut self, through: u64, key: u8, select: Select) -> Result<Option<Document>> {
        self.check(through)?;
        if key == 255 {
            return Err(Failure::Invalid);
        }
        let time = match select {
            Select::Latest => i64::MAX,
            Select::Effective(t) => t,
            _ => return Err(Failure::Invalid),
        };
        for i in 0..through as usize {
            if let Some(j) = self.book.rows[i]
                .keys
                .iter()
                .position(|&(k, t)| k == key && t <= time)
            {
                let doc = Reader::document(&self.input(i)?, i as u64 + 1, j as u16)?;
                require((doc.key, doc.time) == self.book.rows[i].keys[j])?;
                self.check(through)?;
                return Ok(Some(doc));
            }
        }
        Ok(None)
    }

    pub fn retry(&mut self, through: u64, id: u64, original: &[u8]) -> Result<Option<Decision>> {
        self.check(through)?;
        let Some(i) = self.book.rows[..through as usize]
            .iter()
            .position(|r| r.id == id)
        else {
            return Ok(None);
        };
        let t = self.input(i)?;
        if canonical(&t)? != original {
            return Err(Failure::Invalid);
        }
        let row = &self.book.rows[i];
        self.check(through)?;
        Ok(Some(Decision {
            receipt: Receipt {
                store_id: self.book.selection.anchor.config.domain,
                sequence: i as u64 + 1,
                events: row.keys.len() as u16,
            },
            verdict: row.verdict,
        }))
    }

    pub fn feed(&mut self, through: u64) -> Result<Vec<Delivery>> {
        self.check(through)?;
        let mut feed = vec![];
        for i in 0..through as usize {
            if self.book.rows[i].verdict != Verdict::Committed {
                continue;
            }
            let t = self.input(i)?;
            let position = i as u64 + 1;
            let changes = (0..t.writes.len())
                .map(|j| Reader::document(&t, position, j as u16))
                .collect::<Result<_>>()?;
            feed.push(Delivery {
                branch: 0,
                position,
                request: t.id,
                changes,
            });
        }
        self.check(through)?;
        Ok(feed)
    }

    pub fn audit(&mut self) -> Result<()> {
        self.check(self.tip().slot)?;
        let mut all = vec![];
        for n in 0..self.book.pages.len() {
            all.extend(self.page(n)?);
        }
        require(sum(&all) == self.book.complete)?;
        self.check(self.tip().slot)
    }
}
