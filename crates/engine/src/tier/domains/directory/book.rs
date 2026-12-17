//! A bounded, authenticated address per original extent.
use super::*;
use redb::ReadTransaction;

pub(crate) const ADDRESSES: TableDefinition<u64, &[u8]> =
    TableDefinition::new("qoredb.domain.containers.v1");
pub(crate) const LIMIT: usize = 32;
pub(crate) const RANGES: usize = 128;
const HEADER: usize = 100;
const ROW: usize = 84;

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PackMode {
    Stripe,
    Range,
}

#[derive(Debug, Serialize)]
pub struct PackStamp {
    pub root: String,
    pub containers: u64,
    pub row_bytes: u64,
    pub header_bytes: u64,
    pub key_bytes: u64,
}

#[derive(Debug, Serialize, Clone, Copy, Default, PartialEq, Eq)]
pub struct PackIo {
    pub header_bytes: u64,
    pub reads: u64,
    pub row_bytes: u64,
}

pub(crate) struct Book {
    db: Arc<Database>,
    tree: Hash,
    leaves: usize,
    pub mode: PackMode,
    pub root: Hash,
    io: Mutex<PackIo>,
}

#[derive(Clone, Copy)]
pub(crate) struct Address {
    pub start: u64,
    pub through: u64,
    pub offset: [usize; 8],
    pub lengths: [usize; 8],
    pub bytes: u64,
}

fn key(after: u64) -> Result<u64> {
    after
        .checked_add(1)
        .ok_or(Error::Corrupt("container key overflow"))
}

impl Address {
    fn encode(&self) -> Vec<u8> {
        let mut b = b"QPA1".to_vec();
        b.extend(self.start.to_be_bytes());
        b.extend(self.through.to_be_bytes());
        for n in self.offset.into_iter().chain(self.lengths) {
            b.extend((n as u32).to_be_bytes());
        }
        b
    }

    pub fn name(&self) -> String {
        format!("{:016x}.qpc", self.start)
    }

    pub fn place(&self, unit: &mut Unit) -> Result<()> {
        for route in &mut unit.routes {
            for role in 0..4 {
                let slot = route.slots[role];
                if self.offset[slot] + unit.lengths[slot] > self.lengths[slot] {
                    return Err(Error::Corrupt("slot outside packed address"));
                }
                route.offsets[role] += self.offset[slot];
            }
        }
        unit.name = self.name();
        unit.lengths[..8].copy_from_slice(&self.lengths);
        Ok(())
    }
}

pub(crate) fn install(
    tx: &WriteTransaction,
    units: &[Unit],
    generation: Hash,
) -> Result<PackStamp> {
    let mut table = tx.open_table(ADDRESSES).storage()?;
    if table.len().storage()? != 0 {
        return Err(Error::Corrupt("stale container addresses"));
    }
    let mut entries = Vec::new();
    let mut leaves = Vec::new();
    let mut containers = 0;
    let mut first = 0;
    while first < units.len() {
        let mut end = first;
        let mut lengths = [0; 8];
        let mut rows = 0;
        let mut bytes = 0;
        for unit in units.iter().skip(first).take(LIMIT) {
            let n = unit.routes.len();
            let h = unit.lengths[0] + unit.lengths[1];
            if end > first && (rows + n > RANGES || bytes + h > EXTENT_BYTES) {
                break;
            }
            if n == 0 || h == 0 || h > EXTENT_BYTES {
                return Err(Error::Corrupt("oversized container member"));
            }
            for (total, &v) in lengths.iter_mut().zip(&unit.lengths) {
                *total += v;
            }
            rows += n;
            bytes += h;
            end += 1;
        }
        let mut offset = [0; 8];
        for unit in &units[first..end] {
            let id = unit.routes[0]
                .loc
                .extent
                .ok_or(Error::Corrupt("missing packed extent"))?
                .id;
            let addr = Address {
                start: units[first].after,
                through: units[end - 1].through,
                offset,
                lengths,
                bytes: 0,
            };
            let raw = addr.encode();
            leaves.push(tree::leaf(unit.after, entries.len() as u32, &raw, &id));
            entries.push((unit.after, raw, id));
            for (total, &v) in offset.iter_mut().zip(&unit.lengths) {
                *total += v;
            }
        }
        containers += 1;
        first = end;
    }
    let tree = tree::Tree::new(leaves)?;
    let mut row_bytes = 0;
    for (i, (after, mut raw, id)) in entries.into_iter().enumerate() {
        raw.extend((i as u32).to_be_bytes());
        raw.extend(id);
        tree.append(i, &mut raw);
        if table
            .insert(key(after)?, raw.as_slice())
            .storage()?
            .is_some()
        {
            return Err(Error::Corrupt("duplicate packed address"));
        }
        row_bytes += raw.len() as u64;
    }
    let mut header = b"QPH1".to_vec();
    header.extend(generation);
    header.extend(tree.root());
    let root = Sha256::digest(&header);
    header.extend(root);
    table.insert(0, header.as_slice()).storage()?;
    Ok(PackStamp {
        root: hex(&root),
        containers,
        row_bytes,
        header_bytes: HEADER as u64,
        key_bytes: 8 * (1 + units.len() as u64),
    })
}

fn read_header(read: &ReadTransaction, generation: &str) -> Result<Option<(Hash, Hash, u64)>> {
    let table = match read.open_table(ADDRESSES) {
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        other => other.storage()?,
    };
    let raw = table
        .get(0)
        .storage()?
        .ok_or(Error::Corrupt("missing container header"))?;
    let h = raw.value();
    if h.len() != HEADER
        || &h[..4] != b"QPH1"
        || hex(&h[4..36]) != generation
        || Sha256::digest(&h[..68]).as_slice() != &h[68..]
    {
        return Err(Error::Corrupt("invalid container header"));
    }
    Ok(Some((
        h[36..68].try_into().expect("tree"),
        h[68..].try_into().expect("root"),
        table.len().storage()?,
    )))
}

pub(crate) fn token(read: &ReadTransaction, generation: &str) -> Result<Option<String>> {
    Ok(read_header(read, generation)?.map(|(_, root, _)| format!("{}:{}", generation, hex(&root))))
}

impl Book {
    pub fn open(d: &Directory, expected: &str, mode: PackMode) -> Result<Self> {
        let read = d.db.begin_read().storage()?;
        let (tree, root, count) = read_header(&read, &hex(&d.generation))?
            .ok_or(Error::Invalid("missing container index"))?;
        if d.n != 4 || hex(&root) != expected || count != d.leaves as u64 + 1 {
            return Err(Error::Invalid("wrong container generation or census"));
        }
        Ok(Self {
            db: d.db.clone(),
            tree,
            leaves: d.leaves,
            mode,
            root,
            io: Mutex::new(PackIo {
                header_bytes: HEADER as u64,
                ..Default::default()
            }),
        })
    }

    pub fn io(&self) -> PackIo {
        *self.io.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn lookup(&self, after: u64, id: Hash) -> Result<Address> {
        let read = self.db.begin_read().storage()?;
        let table = read.open_table(ADDRESSES).storage()?;
        let value = table
            .get(key(after)?)
            .storage()?
            .ok_or(Error::Corrupt("missing packed address"))?;
        let raw = value.value();
        let (end, expected) = tree::authenticate(raw, after, self.leaves, &self.tree)?;
        if end != ROW || expected != id || &raw[..4] != b"QPA1" {
            return Err(Error::Corrupt("wrong packed extent identity"));
        }
        let word = |i| u64::from_be_bytes(raw[i..i + 8].try_into().expect("word"));
        let sizes = |base| {
            std::array::from_fn(|i| {
                let at = base + i * 4;
                u32::from_be_bytes(raw[at..at + 4].try_into().expect("size")) as usize
            })
        };
        let row = Address {
            start: word(4),
            through: word(12),
            offset: sizes(20),
            lengths: sizes(52),
            bytes: raw.len() as u64,
        };
        if row.start > after
            || after >= row.through
            || row
                .lengths
                .iter()
                .zip(row.offset)
                .any(|(&len, base)| base > len || len > EXTENT_BYTES)
        {
            return Err(Error::Corrupt("invalid packed extent bounds"));
        }
        let mut io = self.io.lock().unwrap_or_else(|e| e.into_inner());
        io.reads = io.reads.saturating_add(1);
        io.row_bytes = io.row_bytes.saturating_add(row.bytes);
        Ok(row)
    }
}
