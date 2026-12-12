use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::roots::Cut;
use super::{Error, Result};

pub type Id = (u8, u8);
pub type Manifest = [u8; 32];

#[derive(Debug, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Record {
    id: Id,
    key: char,
    time: u8,
    handle: u8,
}

const fn row(tx: u8, ordinal: u8, key: char, time: u8, handle: u8) -> Record {
    Record {
        id: (tx, ordinal),
        key,
        time,
        handle,
    }
}

const MOVED: [Record; 3] = [
    row(1, 0, 'A', 10, 1),
    row(2, 0, 'A', 30, 2),
    row(2, 1, 'B', 30, 3),
];
const OTHER: [Record; 2] = [row(1, 1, 'B', 10, 4), row(2, 2, 'C', 30, 5)];
pub const LATE: [Record; 2] = [row(3, 0, 'A', 20, 6), row(3, 1, 'C', 40, 7)];
const ERASED: Id = (2, 1);

// The model stores opaque handles, not plaintext or real cryptographic keys.
#[derive(Clone, Serialize, Deserialize)]
pub struct Pack(pub Vec<Record>);

impl Pack {
    pub fn initial() -> Self {
        Self(MOVED.to_vec())
    }

    pub fn manifest(&self) -> Manifest {
        let mut logical = self.0.clone();
        logical.sort_by_key(|r| r.id);
        digest(&logical)
    }
}

fn digest(records: &[Record]) -> Manifest {
    Sha256::digest(serde_json::to_vec(records).unwrap()).into()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    domain: u8,
    epoch: u8,
    erased: Option<Id>,
}

impl Policy {
    pub fn initial() -> Self {
        Self {
            domain: 1,
            epoch: 0,
            erased: None,
        }
    }

    pub fn erase(&mut self) {
        assert_eq!(*self, Self::initial());
        self.epoch += 1;
        self.erased = Some(ERASED);
    }

    pub fn foreign(self) -> Self {
        Self { domain: 2, ..self }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
pub enum Fact {
    Live(Id, u8),
    NotRetained(Id),
    Deleted { id: Id, predecessor: Id },
    Never,
}

#[derive(Clone)]
pub struct Catalog {
    pub companion: Option<Pack>,
    tail: Option<[Record; 2]>,
    fork_delete: Option<(Id, Id, u8)>,
    receipts: Vec<(u8, Manifest)>,
    expected: Manifest,
    moved_id: Manifest,
}

impl Catalog {
    pub fn base() -> Self {
        let other = Pack(OTHER.to_vec());
        Self {
            expected: other.manifest(),
            moved_id: Pack::initial().manifest(),
            companion: Some(other),
            tail: None,
            fork_delete: None,
            receipts: vec![
                (11, digest(&[MOVED[0], OTHER[0]])),
                (12, digest(&[MOVED[1], MOVED[2], OTHER[1]])),
            ],
        }
    }

    pub fn delete_on_fork(&mut self, parent: &ReadView<'_>) {
        let Fact::Live(predecessor, _) = parent.point(Cut::Main(2), 'A', None) else {
            panic!("missing fork predecessor");
        };
        self.fork_delete = Some(((4, 0), predecessor, 35));
    }

    pub fn commit(&mut self, request: u8, events: &[Record]) -> Result<usize> {
        let intent = digest(events);
        if let Some(pos) = self.receipts.iter().position(|(id, _)| *id == request) {
            return (self.receipts[pos].1 == intent)
                .then_some(pos + 1)
                .ok_or(Error::Conflict);
        }
        if self.tail.is_some() || events != LATE {
            return Err(Error::Conflict);
        }
        self.tail = Some(LATE);
        self.receipts.push((request, intent));
        Ok(self.receipts.len())
    }

    pub fn retry_all(&mut self) {
        assert_eq!(self.commit(11, &[MOVED[0], OTHER[0]]), Ok(1));
        assert_eq!(self.commit(12, &[MOVED[1], MOVED[2], OTHER[1]]), Ok(2));
        assert_eq!(self.commit(13, &LATE), Ok(3));
        assert_eq!(self.commit(12, &LATE), Err(Error::Conflict));
        assert_eq!(self.commit(11, &[OTHER[0], MOVED[0]]), Err(Error::Conflict));
        assert_eq!(self.receipts.len(), 3);
    }

    pub fn open<'a>(
        &self,
        moved: &Pack,
        supplied: Policy,
        authority: Option<&'a Policy>,
    ) -> Result<ReadView<'a>> {
        let policy = authority.ok_or(Error::Policy)?;
        if *policy != supplied || supplied.domain != 1 {
            return Err(Error::Policy);
        }
        let other = self.companion.as_ref().ok_or(Error::Coverage)?;
        if other.manifest() != self.expected || moved.manifest() != self.moved_id {
            return Err(Error::Coverage);
        }
        let mut rows = moved.0.clone();
        rows.extend_from_slice(&other.0);
        if let Some(tail) = self.tail {
            rows.extend_from_slice(&tail);
        }
        rows.sort_by_key(|r| r.id);
        Ok(ReadView {
            rows,
            policy,
            fork_delete: self.fork_delete,
        })
    }
}

// A view is scoped to one checked read. A logical pin never caches permission.
#[derive(Debug)]
pub struct ReadView<'a> {
    rows: Vec<Record>,
    policy: &'a Policy,
    fork_delete: Option<(Id, Id, u8)>,
}

impl ReadView<'_> {
    fn fact(&self, record: &Record) -> Fact {
        if Some(record.id) == self.policy.erased {
            Fact::NotRetained(record.id)
        } else {
            Fact::Live(record.id, record.handle)
        }
    }

    pub fn point(&self, cut: Cut, key: char, effective: Option<u8>) -> Fact {
        let through = match cut {
            Cut::Main(n) => n,
            Cut::Fork => 2,
        };
        let selected = self
            .rows
            .iter()
            .filter(|r| r.id.0 <= through && r.key == key && effective.is_none_or(|t| r.time <= t))
            .max_by_key(|r| (effective.map(|_| r.time), r.id));
        if cut == Cut::Fork
            && key == 'A'
            && let Some((id, predecessor, time)) = self.fork_delete
            && effective.is_none_or(|t| time <= t)
        {
            return Fact::Deleted { id, predecessor };
        }
        selected.map_or(Fact::Never, |r| self.fact(r))
    }

    pub fn exact(&self, id: Id) -> Fact {
        self.rows
            .iter()
            .find(|r| r.id == id)
            .map_or(Fact::Never, |r| self.fact(r))
    }

    pub fn feed(&self, after: u8) -> Vec<(u8, Vec<Fact>)> {
        self.rows
            .chunk_by(|a, b| a.id.0 == b.id.0)
            .filter(|group| group[0].id.0 > after)
            .map(|group| (group[0].id.0, group.iter().map(|r| self.fact(r)).collect()))
            .collect()
    }
}

#[derive(Clone)]
pub struct Backup {
    pub original: Pack,
    pub manifest: Manifest,
    pub catalog: Catalog,
    pub old_policy: Policy,
}

impl Backup {
    pub fn restore<'a>(
        &self,
        supplied: Policy,
        authority: Option<&'a Policy>,
    ) -> Result<ReadView<'a>> {
        if self.original.manifest() != self.manifest {
            return Err(Error::Coverage);
        }
        self.catalog.open(&self.original, supplied, authority)
    }
}
