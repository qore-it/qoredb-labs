//! Three independently replaceable indexes. Only their joint head is visible.
use super::{Blob, Disk, Error, Head, Lane, MAX_DEPTH, Pin, Result, add, disk, id, journal, tree};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) enum Index {
    Order,
    Requests,
    State,
}
pub(super) type Changes = BTreeMap<Vec<u8>, Vec<u8>>;

pub(super) struct Session<'a> {
    pub disk: &'a mut Disk,
    pub head: Head,
    writes: Vec<(Blob, Vec<u8>)>,
    bytes: u64,
    retired: Vec<Blob>,
    history: super::banks::History,
    #[cfg(test)]
    pub verified: super::skein::Cache,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Branch {
    pub parent: Option<Pin>,
    pub through: u64,
    pub depth: u8,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EventRef {
    pub position: u64,
    pub ordinal: u16,
    #[cfg(test)]
    #[serde(rename = "g", default, skip_serializing_if = "Option::is_none")]
    pub live_bytes: Option<u32>,
}

// Zero-escape strings and terminate below every extension. This preserves
// bytewise range order, including for caller IDs containing NUL.
fn component(key: &mut Vec<u8>, name: &str) {
    for b in name.bytes() {
        key.push(b);
        if b == 0 {
            key.push(255);
        }
    }
    key.extend([0, 0]);
}
pub(super) fn named(tag: u8, branch: &str) -> Vec<u8> {
    let mut key = vec![tag];
    component(&mut key, branch);
    key
}
pub(super) fn request(branch: &str, name: &str) -> Vec<u8> {
    let mut key = named(b'R', branch);
    component(&mut key, name);
    key
}
pub(super) fn feed(branch: &str, seq: u64) -> Vec<u8> {
    let mut key = named(b'F', branch);
    key.extend(seq.to_be_bytes());
    key
}
pub(super) fn entity(branch: &str, name: &str) -> Vec<u8> {
    let mut key = named(b'V', branch);
    component(&mut key, name);
    key
}
pub(super) fn event(branch: &str, name: &str, seq: u64) -> Vec<u8> {
    let mut key = entity(branch, name);
    key.extend(seq.to_be_bytes());
    key
}
pub(super) fn decode_name(key: &[u8], prefix: &[u8]) -> Result<String> {
    let invalid = Error::Corrupt("bad entity key");
    let tail = key.strip_prefix(prefix).ok_or(invalid)?;
    let raw = tail
        .get(..tail.len().saturating_sub(8))
        .and_then(|s| s.strip_suffix(&[0, 0]))
        .ok_or(Error::Corrupt("bad entity suffix"))?;
    let mut bytes = Vec::new();
    let mut it = raw.iter();
    while let Some(&b) = it.next() {
        if b == 0 && it.next() != Some(&255) {
            return Err(Error::Corrupt("unescaped entity"));
        }
        bytes.push(b);
    }
    let s = String::from_utf8(bytes).map_err(|_| Error::Corrupt("bad entity ID"))?;
    id(&s).map_err(|_| Error::Corrupt("entity length"))?;
    Ok(s)
}

impl Head {
    pub fn root(&self, index: Index) -> &tree::Root {
        match index {
            Index::Order => &self.order,
            Index::Requests => &self.requests,
            Index::State => &self.state,
        }
    }
    pub(super) fn counts(&self) -> Result<()> {
        #[cfg(test)]
        if let Some(route) = &self.eyelet {
            route.validate(self)?;
        }
        let expected = [
            self.branches.saturating_sub(1),
            self.commits,
            self.events,
            self.consumers,
        ]
        .into_iter()
        .try_fold(0, add)?;
        if self.branches == 0
            || self.main > self.commits
            || self.commits > self.positions
            || self.events < self.commits
            || self.packs > self.positions
            || self.packs < self.positions.div_ceil(super::MAX_GROUP as u64)
            || self.order.count() != self.packs
            || self.requests.count() != self.positions
            || self.state.count() != expected
        {
            return Err(Error::Corrupt("inconsistent coverage"));
        }
        Ok(())
    }
}

impl<'a> Session<'a> {
    pub fn new(disk: &'a mut Disk, head: &Head) -> Self {
        Self {
            disk,
            head: head.clone(),
            writes: vec![],
            retired: vec![],
            history: Default::default(),
            #[cfg(test)]
            verified: Default::default(),
            bytes: 0,
        }
    }
    pub fn dirty(&self) -> bool {
        !self.writes.is_empty()
    }
    pub fn finish(mut self, old: &Head) -> Result<Head> {
        self.head.counts()?;
        self.head.revision = add(old.revision, 1)?;
        self.disk
            .publish(old, &self.head, &self.writes, self.retired, &self.history)?;
        Ok(self.head)
    }
    pub fn stage(&mut self, lane: Lane, raw: Vec<u8>) -> Result<Blob> {
        self.stage_at(lane, self.writes.len() as u64, raw)
    }
    fn stage_at(&mut self, lane: Lane, id: u64, raw: Vec<u8>) -> Result<Blob> {
        let bytes = raw.len() as u64;
        let total = add(self.bytes, bytes)?;
        if total > journal::MAX_STAGE
            || self.writes.len() + self.retired.len() >= journal::MAX_FILES
        {
            return Err(Error::Limit("publication workspace"));
        }
        let pin = Blob {
            lane,
            revision: add(self.head.revision, 1)?,
            id,
            digest: disk::digest(&raw),
            bytes,
        };
        pin.validate()?;
        self.writes.push((pin.clone(), raw));
        self.bytes = total;
        Ok(pin)
    }
    pub fn retire(&mut self, pin: Blob) -> Result<()> {
        if pin.revision > self.head.revision {
            return Err(Error::Corrupt("retiring staged data"));
        }
        if self.writes.len() + self.retired.len() >= journal::MAX_FILES {
            return Err(Error::Limit("retirement workspace"));
        }
        self.retired.push(pin);
        Ok(())
    }
    pub fn check(&mut self) -> Result<()> {
        self.head.counts()?;
        for index in [Index::Order, Index::Requests, Index::State] {
            tree::check(self, &self.head.root(index).clone())?;
        }
        if self.head.positions > 0 {
            let last = self.decision(self.head.positions)?;
            if self.position(&last.branch, &last.outcome.request_id)? != Some(last.position) {
                return Err(Error::Corrupt("tip retry coverage"));
            }
        }
        Ok(())
    }
    pub fn fetch<T: DeserializeOwned>(&mut self, index: Index, key: &[u8]) -> Result<Option<T>> {
        let root = self.head.root(index).clone();
        tree::get(self, &root, key)?
            .map(|raw| Ok(serde_json::from_slice(&raw)?))
            .transpose()
    }
    pub fn apply(&mut self, index: Index, changes: &Changes) -> Result<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let old = self.head.root(index).clone();
        #[cfg(test)]
        let before = (
            self.writes.len(),
            self.disk.capture.as_ref().map_or(0, |c| c.reads.len()),
        );
        self.history.begin();
        let new = tree::apply(self, &old, changes)?;
        self.history.end();
        #[cfg(test)]
        if matches!(index, Index::Order)
            && let Some(c) = &mut self.disk.capture
        {
            c.eyelet.order_reads.extend(before.1..c.reads.len());
            c.eyelet
                .order_writes
                .extend(self.writes[before.0..].iter().map(|(p, _)| p.id));
        }
        *match index {
            Index::Order => &mut self.head.order,
            Index::Requests => &mut self.head.requests,
            Index::State => &mut self.head.state,
        } = new;
        Ok(())
    }
    pub fn branch(&mut self, name: &str) -> Result<Branch> {
        id(name)?;
        if name == "main" {
            return Ok(Branch {
                parent: None,
                through: self.head.main,
                depth: 0,
            });
        }
        let branch = self
            .fetch::<Branch>(Index::State, &named(b'B', name))?
            .ok_or(Error::Invalid("unknown branch"))?;
        let parent = branch
            .parent
            .as_ref()
            .ok_or(Error::Corrupt("missing parent"))?;
        if parent.store_id != self.head.domain
            || parent.sequence > branch.through
            || branch.depth == 0
            || branch.depth > MAX_DEPTH
            || branch.through > self.head.commits
        {
            return Err(Error::Corrupt("branch metadata"));
        }
        Ok(branch)
    }
    pub fn validate_pin(&mut self, pin: &Pin) -> Result<Branch> {
        if pin.store_id != self.head.domain {
            return Err(Error::Invalid("foreign pin"));
        }
        let branch = self.branch(&pin.branch)?;
        if pin.sequence > branch.through {
            return Err(Error::Invalid("future pin"));
        }
        Ok(branch)
    }
    pub fn position(&mut self, branch: &str, name: &str) -> Result<Option<u64>> {
        id(name)?;
        self.fetch(Index::Requests, &request(branch, name))
    }
}

impl tree::Pages for Session<'_> {
    fn compact(&self) -> bool {
        self.head.index != super::IndexLayout::Loose
    }
    fn read(&mut self, pin: &Blob) -> Result<Vec<u8>> {
        if pin.lane != Lane::Index || pin.revision > self.head.revision {
            return Err(Error::Corrupt("invalid index pointer"));
        }
        if !self.compact() {
            return self.disk.read(pin);
        }
        let raw = if self.head.index.banked() {
            super::banks::read(self.disk, pin, self.head.pairs)?
        } else {
            self.disk.read(pin)?
        };
        let data = super::banks::unframe(self.head.domain, pin, raw)?;
        if self.head.index == super::IndexLayout::Darn {
            self.history
                .selected(pin, &data, &mut self.disk.work.index_predecessor_peak)
        } else {
            Ok(data)
        }
    }
    fn stage(&mut self, raw: Vec<u8>, previous: Option<&Blob>) -> Result<Blob> {
        if !self.compact() {
            return self.stage(Lane::Index, raw);
        }
        let id = if self.head.index.banked() {
            super::banks::address(&mut self.head.pairs, previous)?
        } else {
            self.writes.len() as u64
        };
        let body = if self.head.index == super::IndexLayout::Darn {
            self.history.successor(id, previous, raw)?
        } else {
            raw
        };
        let bytes = super::banks::frame(self.head.domain, add(self.head.revision, 1)?, id, body)?;
        self.stage_at(Lane::Index, id, bytes)
    }
    fn retire(&mut self, pin: Blob) -> Result<()> {
        if pin.lane != Lane::Index {
            return Err(Error::Corrupt("invalid retired index"));
        }
        self.retire(pin)
    }
}
