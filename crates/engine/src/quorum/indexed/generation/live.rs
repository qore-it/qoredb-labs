use super::{
    format::Route,
    mount::custody::{Stamp, checked},
    *,
};
use crate::handoff::branches::Document;
use std::{fs::File, os::unix::fs::FileExt, path::PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Transcript,
    Direct,
    Ordered8,
    Concentrated,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Bill {
    pub requests: u64,
    pub physical: u64,
    pub roles: [u64; 6],
    pub credited: u64,
    pub scrubbed: u64,
    pub unavailable: u64,
}

struct Live {
    role: usize,
    file: File,
    path: PathBuf,
    stamp: Stamp,
}

pub struct Archive {
    seal: Seal,
    owners: Vec<Live>,
    stamps: Vec<Vec<Hash>>,
    routes: Vec<Route>,
}

pub struct Round<'a> {
    pub documents: Vec<Document>,
    archive: &'a Archive,
    seen: BTreeSet<(usize, usize)>,
    bill: Bill,
}

impl Seal {
    pub(super) fn stripes(&self) -> usize {
        self.bytes.div_ceil(PAGE * self.k)
    }
    fn page(&self, p: usize, parts: &[(usize, &[u8])], expected: &Hash) -> Result<Vec<u8>> {
        let lane = p % self.k;
        let page = if let Some((_, raw)) = parts.iter().find(|(i, _)| *i == lane || self.k == 1) {
            raw.to_vec()
        } else {
            codec::data_page(self.k, lane, &parts[..self.k], expected).ok_or(Failure::Corrupt)?
        };
        require(sum(&page) == *expected)?;
        Ok(page)
    }
}

impl Archive {
    /// Return an authenticated systematic page, not a new generation or a repair grant.
    pub fn recover_page(&self, role: usize, stripe: usize) -> Result<Vec<u8>> {
        if role >= self.seal.k || stripe >= self.seal.stripes() {
            return Err(Failure::Invalid);
        }
        self.check()?;
        let mut pass = self.begin();
        let bytes = pass.logical_page(stripe * self.seal.k + role)?;
        self.check()?;
        Ok(bytes)
    }

    /// Bind complete, fresh owners. No page credit crosses into the next audit.
    pub fn open(dir: &Path, seal: &Seal, missing: u8) -> Result<(Self, Vec<u8>)> {
        let k = seal.k;
        if missing.count_ones() > 2 || missing >> (k + 2) != 0 {
            return Err(Failure::Unavailable);
        }
        let role = (0..3)
            .find(|i| missing & (1 << i) == 0)
            .ok_or(Failure::Unavailable)?;
        let header = seal.header();
        let n = seal.stripes();
        let path = dir.join(format!("{role}.root"));
        let (_, _, root) = checked(&path, header.len() + (k + 2) * (n + 1) * 32)?;
        Self::open_checked(dir, seal, missing, &root)
    }

    pub(super) fn open_checked(
        dir: &Path,
        seal: &Seal,
        missing: u8,
        root: &[u8],
    ) -> Result<(Self, Vec<u8>)> {
        let header = seal.header();
        let k = seal.k;
        let n = seal.stripes();
        require(
            missing.count_ones() <= 2
                && missing >> (k + 2) == 0
                && root.len() == header.len() + (k + 2) * (n + 1) * 32
                && sum(root) == seal.digest
                && root.starts_with(&header),
        )?;
        let mut owners = vec![];
        let mut stamps = vec![];
        let mut contents = vec![];
        for (i, entry) in root[header.len()..].chunks((n + 1) * 32).enumerate() {
            let (pack, pages) = entry.split_at(32);
            stamps.push(pages.as_chunks::<32>().0.to_vec());
            if missing & (1 << i) != 0 {
                continue;
            }
            let path = std::path::absolute(dir.join(format!("{i}.pack")))
                .map_err(|_| Failure::Unavailable)?;
            let (file, stamp, bytes) = checked(&path, n * PAGE)?;
            require(
                sum(&bytes) == pack
                    && bytes
                        .as_chunks::<PAGE>()
                        .0
                        .iter()
                        .zip(&stamps[i])
                        .all(|(p, h)| sum(p) == *h),
            )?;
            contents.push((i, bytes));
            owners.push(Live {
                role: i,
                file,
                path,
                stamp,
            });
        }
        let mut raw = Vec::with_capacity(n * k * PAGE);
        for stripe in 0..n {
            let parts = contents
                .iter()
                .map(|(i, bytes)| (*i, &bytes[stripe * PAGE..(stripe + 1) * PAGE]))
                .collect::<Vec<_>>();
            for (lane, hashes) in stamps.iter().take(k).enumerate() {
                raw.extend(seal.page(stripe * k + lane, &parts, &hashes[stripe])?);
            }
        }
        require(raw[seal.bytes..].iter().all(|&b| b == 0))?;
        let (canonical, routes) = format::restore(seal, &raw[..seal.bytes])?;
        let archive = Self {
            seal: seal.clone(),
            owners,
            stamps,
            routes,
        };
        archive.check()?;
        Ok((archive, canonical))
    }

    pub(super) fn checked_rows(&self, rows: &[Row]) -> Result<Vec<Document>> {
        let mut docs = Vec::with_capacity(self.routes.len());
        for r in &self.routes {
            let i = (r.slot - 1) as usize - self.seal.first;
            let (input, decision) = rows.get(i).ok_or(Failure::Corrupt)?;
            require(decision.verdict == Verdict::Committed && decision.receipt.sequence == r.slot)?;
            let mut doc = Reader::document(input, r.slot, r.ordinal)?;
            doc.previous = r.previous;
            docs.push(doc);
        }
        self.check()?;
        Ok(docs)
    }

    fn check(&self) -> Result<()> {
        for o in &self.owners {
            o.stamp.matches(&o.file, &o.path)?;
        }
        Ok(())
    }

    fn fetch(&self, o: &Live, stripe: usize) -> Result<Vec<u8>> {
        let mut bytes = vec![0; PAGE];
        o.file
            .read_exact_at(&mut bytes, (stripe * PAGE) as u64)
            .map_err(|_| Failure::Unavailable)?;
        require(sum(&bytes) == self.stamps[o.role][stripe])?;
        Ok(bytes)
    }

    /// Exact version, not a current key lookup or proof of global absence.
    pub fn version(&self, id: VersionId) -> Result<Document> {
        self.check()?;
        let index = self
            .routes
            .binary_search_by_key(&(id.transaction, id.ordinal), |r| (r.slot, r.ordinal))
            .map_err(|_| Failure::Stale)?;
        let mut round = self.begin();
        round.batch(&self.routes[index..=index], false)?;
        self.check()?;
        round.documents.pop().ok_or(Failure::Corrupt)
    }

    fn begin(&self) -> Round<'_> {
        Round {
            archive: self,
            documents: vec![],
            seen: BTreeSet::new(),
            bill: Bill::default(),
        }
    }

    pub fn probe(&self, mode: Probe) -> Result<Round<'_>> {
        self.check()?;
        let mut round = self.begin();
        let width = if mode == Probe::Ordered8 { 8 } else { 1 };
        for group in self.routes.chunks(width) {
            let batch = if mode == Probe::Concentrated {
                &self.routes[..1]
            } else {
                group
            };
            round.batch(batch, mode == Probe::Transcript)?;
        }
        self.check()?;
        Ok(round)
    }
}

impl Round<'_> {
    fn logical_page(&mut self, p: usize) -> Result<Vec<u8>> {
        let a = self.archive;
        let k = a.seal.k;
        let stripe = p / k;
        let lane = p % k;
        let direct = a.owners.iter().position(|o| k == 1 || o.role == lane);
        let sources = match direct {
            Some(i) => &a.owners[i..=i],
            None => &a.owners[..k],
        };
        let mut data = vec![];
        for o in sources {
            let bytes = a.fetch(o, stripe)?;
            self.bill.physical += 1;
            self.bill.roles[o.role] += 1;
            data.push((o.role, bytes));
        }
        let parts = data
            .iter()
            .map(|(i, bytes)| (*i, bytes.as_slice()))
            .collect::<Vec<_>>();
        let page = a.seal.page(p, &parts, &a.stamps[lane][stripe])?;
        for o in sources {
            self.seen.insert((o.role, stripe));
        }
        Ok(page)
    }

    fn batch(&mut self, group: &[Route], whole: bool) -> Result<()> {
        let layout = self.archive.seal.layout;
        let mut pages = BTreeMap::new();
        for r in group {
            let index = r.first + usize::from(r.ordinal);
            let range = if whole {
                r.first..r.first + r.width
            } else {
                index..index + 1
            };
            for value in range {
                let at = layout.start(value);
                for page in at / PAGE..(at + SIZE).div_ceil(PAGE) {
                    if let std::collections::btree_map::Entry::Vacant(e) = pages.entry(page) {
                        e.insert(self.logical_page(page)?);
                    }
                }
            }
            let at = layout.start(index);
            let mut bytes = Vec::with_capacity(SIZE);
            for page in at / PAGE..(at + SIZE).div_ceil(PAGE) {
                let block = pages.get(&page).ok_or(Failure::Corrupt)?;
                bytes.extend_from_slice(
                    &block[at.saturating_sub(page * PAGE)..(at + SIZE - page * PAGE).min(PAGE)],
                );
            }
            let text = String::from_utf8(bytes).map_err(|_| Failure::Corrupt)?;
            self.documents.push(Document {
                key: r.key,
                id: VersionId {
                    transaction: r.slot,
                    ordinal: r.ordinal,
                },
                previous: r.previous,
                time: r.time,
                edit: Edit::Put(text),
            });
            self.bill.requests += 1;
        }
        Ok(())
    }

    /// Complete the physical pass. Omitted holders remain an explicit debt.
    pub fn finish(mut self) -> Result<Bill> {
        let a = self.archive;
        a.check()?;
        self.bill.credited = self.seen.len() as u64;
        let n = a.seal.stripes();
        for o in &a.owners {
            for stripe in 0..n {
                if !self.seen.contains(&(o.role, stripe)) {
                    a.fetch(o, stripe)?;
                    self.bill.scrubbed += 1;
                }
            }
        }
        self.bill.unavailable = ((a.seal.k + 2 - a.owners.len()) * n) as u64;
        require(self.bill.credited + self.bill.scrubbed == (a.owners.len() * n) as u64)?;
        a.check()?;
        Ok(self.bill)
    }
}
