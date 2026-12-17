//! A redb root commits to route records and expected per-file digests.
use super::*;
use redb::{Database, ReadableDatabase, ReadableTableMetadata, TableDefinition, WriteTransaction};
use std::fmt::Write as _;
mod attest;
pub(crate) mod book;
pub(crate) mod flow;
mod tree;
pub use attest::DomainPrefix;

pub(crate) const TABLE: TableDefinition<u64, &[u8]> =
    TableDefinition::new("qoredb.domain.routes.v1");
pub(crate) const ROOT_BYTES: usize = 173;
type Hash = [u8; 32];

pub(crate) fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(64);
    for b in bytes {
        write!(text, "{b:02x}").expect("string");
    }
    text
}

fn at(after: u64) -> Result<u64> {
    after
        .checked_mul(2)
        .and_then(|v| v.checked_add(1))
        .filter(|v| *v < u64::MAX)
        .ok_or(Error::Invalid("domain key overflow"))
}

#[derive(Clone, Copy, Default, Debug, Serialize, PartialEq, Eq)]
pub struct DomainDirectoryIo {
    pub root_bytes: u64,
    pub route_reads: u64,
    pub route_bytes: u64,
    pub witness_reads: u64,
    pub witness_bytes: u64,
}

pub(crate) struct Directory {
    db: Arc<Database>,
    seed: Hash,
    tree: Hash,
    pub(super) generation: Hash,
    n: usize,
    leaves: usize,
    io: Mutex<DomainDirectoryIo>,
    pub(crate) book: Option<Box<book::Book>>,
}

pub(crate) struct Rows {
    header: Vec<u8>,
    seed: Hash,
    pending: Vec<(u64, Vec<u8>, Vec<u8>)>,
}

impl Rows {
    pub fn nonce(&self) -> [u8; 16] {
        self.header[5..21].try_into().expect("directory nonce")
    }

    pub fn new(layout: &DomainLayout, marker: &[u8]) -> Result<Self> {
        let mut nonce = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut nonce)?;
        let mut header = b"QDI1".to_vec();
        header.push(layout.groups as u8);
        header.extend(nonce);
        header.extend(Sha256::digest(marker));
        for n in [layout.record_bytes, layout.group_bytes, layout.files] {
            header.extend(n.to_be_bytes());
        }
        header.extend(layout.fingerprint);
        let seed = Sha256::digest(&header).into();
        Ok(Self {
            header,
            seed,
            pending: Vec::new(),
        })
    }

    pub fn add(&mut self, unit: &Unit, hashes: &[Option<Hash>; SLOTS]) -> Result<()> {
        let n = self.header[4] as usize;
        let raw = record::encode(unit, n, &self.seed)?;
        let entry = record::decode(&raw, unit.after, n, &self.seed)?;
        let proofs = record::witnesses(&entry, hashes, &self.seed)?;
        self.pending.push((unit.after, raw, proofs));
        Ok(())
    }

    pub fn write(mut self, tx: &WriteTransaction) -> Result<(Hash, DomainDirectoryIo)> {
        let mut table = tx.open_table(TABLE).storage()?;
        if table.len().storage()? != 0 {
            return Err(Error::Invalid("domain index already enrolled"));
        }
        let leaves = self
            .pending
            .iter()
            .enumerate()
            .map(|(i, (at, route, files))| {
                tree::leaf(*at, i as u32, route, &Sha256::digest(files).into())
            })
            .collect();
        let tree = tree::Tree::new(leaves)?;
        let mut io = DomainDirectoryIo {
            root_bytes: ROOT_BYTES as u64,
            ..Default::default()
        };
        for (i, (after, mut route, witnesses)) in self.pending.into_iter().enumerate() {
            let key = at(after)?;
            route.extend((i as u32).to_be_bytes());
            route.extend(Sha256::digest(&witnesses));
            tree.append(i, &mut route);
            if table.insert(key, route.as_slice()).storage()?.is_some()
                || table
                    .insert(key + 1, witnesses.as_slice())
                    .storage()?
                    .is_some()
            {
                return Err(Error::Corrupt("duplicate domain checkpoint"));
            }
            io.route_bytes += route.len() as u64;
            io.witness_bytes += witnesses.len() as u64;
        }
        self.header.extend(tree.root());
        let generation = Sha256::digest(&self.header);
        self.header.extend(generation);
        if self.header.len() != ROOT_BYTES {
            return Err(Error::Corrupt("unexpected directory header size"));
        }
        table.insert(0, self.header.as_slice()).storage()?;
        Ok((generation.into(), io))
    }
}

pub(crate) fn header(raw: &[u8]) -> Result<String> {
    if raw.len() != ROOT_BYTES
        || &raw[..4] != b"QDI1"
        || Sha256::digest(&raw[..141]).as_slice() != &raw[141..]
    {
        return Err(Error::Corrupt("invalid domain index header"));
    }
    Ok(hex(&raw[141..]))
}

impl Directory {
    pub fn open(
        db: Arc<Database>,
        layout: &mut DomainLayout,
        marker: &[u8],
        generation: &str,
    ) -> Result<Self> {
        let read = db.begin_read().storage()?;
        let table = match read.open_table(TABLE) {
            Err(redb::TableError::TableDoesNotExist(_)) => {
                return Err(Error::Invalid("missing domain index"));
            }
            result => result.storage()?,
        };
        let value = table
            .get(0)
            .storage()?
            .ok_or(Error::Invalid("missing domain generation"))?;
        let raw = value.value();
        if header(raw)? != generation {
            return Err(Error::Invalid("stale domain generation"));
        }
        if raw[4] as usize != layout.groups
            || Sha256::digest(marker).as_slice() != &raw[21..53]
            || !(1..=4096).contains(&layout.extents)
            || table.len().storage()? != 1 + layout.extents * 2
        {
            return Err(Error::Corrupt("domain directory binding mismatch"));
        }
        let word = |i| u64::from_be_bytes(raw[i..i + 8].try_into().expect("header word"));
        layout.record_bytes = word(53);
        layout.group_bytes = word(61);
        layout.files = word(69);
        layout.fingerprint.copy_from_slice(&raw[77..109]);
        let k = layout.groups as u64 - 2;
        if layout.record_bytes != 192 * layout.ranges + 36 * layout.through
            || layout.group_bytes < layout.source_bytes.div_ceil(k)
            || layout.group_bytes > layout.source_bytes / k + layout.ranges
            || !(layout.extents * layout.groups as u64..=2 * layout.extents * layout.groups as u64)
                .contains(&layout.files)
        {
            return Err(Error::Corrupt("inconsistent domain directory census"));
        }
        layout.coded_bytes = layout
            .group_bytes
            .checked_mul(layout.groups as u64)
            .ok_or(Error::Corrupt("domain volume overflow"))?;
        Ok(Self {
            db,
            seed: Sha256::digest(&raw[..109]).into(),
            tree: raw[109..141].try_into().expect("root"),
            generation: raw[141..].try_into().expect("generation"),
            n: layout.groups,
            leaves: layout.extents as usize,
            book: None,
            io: Mutex::new(DomainDirectoryIo {
                root_bytes: ROOT_BYTES as u64,
                ..Default::default()
            }),
        })
    }

    pub fn io(&self) -> DomainDirectoryIo {
        *self.io.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn load(&self, after: u64) -> Result<(record::Record, Hash, u64)> {
        let read = self.db.begin_read().storage()?;
        let table = read.open_table(TABLE).storage()?;
        let raw = table
            .get(at(after)?)
            .storage()?
            .ok_or(Error::Invalid("expected a domain extent boundary"))?;
        let bytes = raw.value();
        let (end, files) = tree::authenticate(bytes, after, self.leaves, &self.tree)?;
        let record = record::decode(&bytes[..end], after, self.n, &self.seed)?;
        let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
        io.route_bytes = io.route_bytes.saturating_add(bytes.len() as u64);
        io.route_reads = io.route_reads.saturating_add(1);
        Ok((record, files, bytes.len() as u64))
    }

    pub(super) fn select(&self, loc: Locator) -> Result<Unit> {
        if self.n == 4 {
            let mut unit = record::direct(loc)?;
            if let Some(book) = &self.book {
                let id = loc.extent.expect("direct extent").id;
                book.lookup(unit.after, id)?.place(&mut unit)?;
            }
            return Ok(unit);
        }
        let part = loc
            .extent
            .ok_or(Error::Corrupt("missing domain extent reference"))?;
        self.load(part.after)?.0.select(loc)
    }

    pub fn route(&self, after: u64) -> Result<record::Record> {
        Ok(self.load(after)?.0)
    }

    pub fn certified(&self, after: u64) -> Result<Certified> {
        let (row, witness, route_bytes) = self.load(after)?;
        let read = self.db.begin_read().storage()?;
        let table = read.open_table(TABLE).storage()?;
        let raw = table
            .get(at(after)? + 1)
            .storage()?
            .ok_or(Error::Corrupt("missing slot commitments"))?;
        let bytes = raw.value();
        if bytes.len() > record::MAX_WITNESS || Sha256::digest(bytes).as_slice() != witness {
            return Err(Error::Corrupt(
                "slot commitments differ from authorized root",
            ));
        }
        let digests = record::parse_witnesses(bytes, &row, &self.seed)?;
        let witness_bytes = bytes.len() as u64;
        let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
        io.witness_reads = io.witness_reads.saturating_add(1);
        io.witness_bytes = io.witness_bytes.saturating_add(witness_bytes);
        Ok(Certified {
            row,
            digests,
            route_bytes,
            witness_bytes,
        })
    }
}

pub(crate) struct Certified {
    pub row: record::Record,
    pub digests: [Option<Hash>; SLOTS],
    pub route_bytes: u64,
    pub witness_bytes: u64,
}
