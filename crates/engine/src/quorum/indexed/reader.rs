use super::*;
use crate::{VersionId, handoff::branches::Document};
use std::{
    fs::File,
    os::unix::fs::{FileExt, MetadataExt},
};

pub(super) struct Section {
    pub offset: u64,
    pub page_sha256: String,
    pub index: PageIndex,
}

pub struct Reader {
    pub(super) file: File,
    pub(super) sections: Vec<Section>,
    pub(super) anchor: Anchor,
    fetched: u64,
}

pub(super) fn read(file: &File, at: u64, size: usize) -> Result<Vec<u8>> {
    let mut v = vec![0; size];
    file.read_exact_at(&mut v, at)
        .map_err(|_| Failure::Unavailable)?;
    Ok(v)
}

pub(super) fn check_file(file: &File, anchor: &Anchor) -> Result<()> {
    let meta = file.metadata().map_err(|_| Failure::Unavailable)?;
    require(meta.is_file() && meta.nlink() == 1 && meta.len() == anchor.bytes)
}

impl Reader {
    /// Authenticate all routing pages against an independently selected tip.
    /// Body hashes are checked on use; call `verify` for complete coverage.
    pub fn open(file: File, anchor: &Anchor) -> Result<Self> {
        check_file(&file, anchor)?;
        let mut offset = 0;
        let mut parent = Head::initial(anchor.config.domain);
        let mut previous = None;
        let mut sections = vec![];
        let mut ids = BTreeSet::new();
        let mut keys = BTreeSet::new();
        while offset < anchor.bytes {
            require(sections.len() < WINDOWS)?;
            let page = read(&file, offset, PAGE)?;
            let n = u32::from_le_bytes(page[..4].try_into().expect("page length")) as usize;
            require(n <= PAGE - 4)?;
            let index: PageIndex =
                serde_json::from_slice(&page[4..4 + n]).map_err(|_| Failure::Corrupt)?;
            index.check()?;
            require(
                index.config == anchor.config
                    && index.term == anchor.term
                    && index.parent == parent
                    && index.previous == previous
                    && index.page()?.as_slice() == page
                    && index.requests.iter().all(|row| ids.insert(row.0))
                    && index.keys.iter().all(|key| keys.insert(key.0)),
            )?;
            let page_sha256 = hash(&page);
            previous = Some(page_sha256.clone());
            parent = index.tip.clone();
            let len = PAGE + index.body_bytes;
            sections.push(Section {
                offset,
                page_sha256,
                index,
            });
            offset += len as u64;
        }
        require(
            offset == anchor.bytes
                && parent == anchor.tip
                && previous.as_ref() == Some(&anchor.last),
        )?;
        Ok(Self {
            file,
            sections,
            anchor: anchor.clone(),
            fetched: 0,
        })
    }

    pub fn tip(&self) -> &Head {
        &self.anchor.tip
    }
    pub fn directory_bytes(&self) -> u64 {
        self.sections.len() as u64 * PAGE as u64
    }
    /// Bytes read by sparse lookups since the last call, excluding directories and audit.
    pub fn take_bytes(&mut self) -> u64 {
        std::mem::take(&mut self.fetched)
    }

    fn input(&mut self, group: usize, i: usize) -> Result<tx::Input> {
        let s = &self.sections[group];
        let Entry(id, at, n, stamp, _) = &s.index.requests[i];
        let raw = read(&self.file, s.offset + (PAGE + at) as u64, *n)?;
        self.fetched += *n as u64;
        require(hash(&raw) == *stamp)?;
        let t: tx::Input = serde_json::from_slice(&raw).map_err(|_| Failure::Corrupt)?;
        require(t.id == *id)?;
        Ok(t)
    }

    fn at(&self, through: u64) -> Result<()> {
        if through > self.anchor.tip.slot {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    pub(super) fn document(t: &tx::Input, transaction: u64, ordinal: u16) -> Result<Document> {
        let w = t.writes.get(usize::from(ordinal)).ok_or(Failure::Corrupt)?;
        Ok(Document {
            key: w.key,
            id: VersionId {
                transaction,
                ordinal,
            },
            previous: None,
            time: w.time,
            edit: w.edit.clone(),
        })
    }

    pub fn point(&mut self, through: u64, key: u8, select: Select) -> Result<Option<Document>> {
        self.at(through)?;
        let until = match select {
            Select::Latest => i64::MAX,
            Select::Effective(time) => time,
            _ => return Err(Failure::Invalid),
        };
        if key == 255 {
            return Err(Failure::Invalid);
        }
        for g in 0..self.sections.len() {
            let index = &self.sections[g].index;
            if let Ok(j) = index.keys.binary_search_by_key(&key, |k| k.0) {
                let Key(_, time, i, ordinal) = index.keys[j];
                let slot = index.parent.slot + i as u64 + 1;
                if time > until || slot > through {
                    return Ok(None);
                }
                let doc = Self::document(&self.input(g, i)?, slot, ordinal)?;
                require(doc.key == key && doc.time == time)?;
                return Ok(Some(doc));
            }
        }
        Ok(None)
    }

    pub fn feed(&mut self, through: u64) -> Result<Vec<Delivery>> {
        self.at(through)?;
        let mut rows = vec![];
        for slot in 0..through as usize {
            let (g, i) = (slot / WIDTH, slot % WIDTH);
            if self.sections[g].index.requests[i].4 != Verdict::Committed {
                continue;
            }
            let t = self.input(g, i)?;
            let position = slot as u64 + 1;
            let changes = (0..t.writes.len())
                .map(|j| Self::document(&t, position, j as u16))
                .collect::<Result<_>>()?;
            rows.push(Delivery {
                branch: 0,
                position,
                request: t.id,
                changes,
            });
        }
        Ok(rows)
    }

    /// The caller supplies the original canonical transcript, not only its request ID.
    pub fn retry(&mut self, through: u64, id: u64, original: &[u8]) -> Result<Option<Decision>> {
        self.at(through)?;
        for g in 0..self.sections.len() {
            let index = &self.sections[g].index;
            let Some(i) = index.requests.iter().position(|r| r.0 == id) else {
                continue;
            };
            let sequence = index.parent.slot + i as u64 + 1;
            if sequence > through {
                return Ok(None);
            }
            let verdict = index.requests[i].4;
            let t = self.input(g, i)?;
            if canonical(&t)? != original {
                return Err(Failure::Invalid);
            }
            let receipt = Receipt {
                store_id: self.anchor.config.domain,
                sequence,
                events: if verdict == Verdict::Committed {
                    t.writes.len() as u16
                } else {
                    0
                },
            };
            return Ok(Some(Decision { receipt, verdict }));
        }
        Ok(None)
    }
}
