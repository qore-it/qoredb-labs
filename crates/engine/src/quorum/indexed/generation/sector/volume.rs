//! One externally selected, ordered set of guarded segments. Not a publication mechanism.
use super::{live::Holder, mount::custody::checked, *};

mod directory;
#[cfg(test)]
mod tests;

const SLOTS: usize = 1536;
const K: usize = 3;
const ROOT: usize = INDEX + SLOTS / 2 + 32 * (K + 3);
const LIMIT: usize = 8;
const MAGIC: &[u8; 8] = b"QDBSEQ01";

pub struct PinSet<'a> {
    pub domain: StoreId,
    pub epoch: u64,
    pub generations: usize,
    pub root_sha256: &'a str,
}

pub struct Volume {
    packs: Vec<Holder>,
    index: Holder,
    directory: Vec<u8>,
    count: usize,
    alignment: Option<Alignment>,
}

fn segment(
    domain: StoreId,
    epoch: u64,
    rows: &[Row],
    first: usize,
    previous: &mut Prev,
) -> Result<Files> {
    encode_rows(domain, K, epoch, rows, first, previous, MAGIC)
}

pub fn pack(domain: StoreId, epoch: u64, source: &[u8]) -> Result<Files> {
    if epoch == 0 || source.len() > 64 << 20 {
        return Err(Failure::Limit);
    }
    let rows: Vec<Row> = serde_json::from_slice(source).map_err(|_| Failure::Invalid)?;
    require(
        rows.len().is_multiple_of(SLOTS)
            && (1..=LIMIT).contains(&(rows.len() / SLOTS))
            && canonical(&rows)? == source,
    )?;
    let mut ids = BTreeSet::new();
    require(rows.iter().all(|r| ids.insert(r.0.id)))?;
    let mut previous = Prev::new();
    let mut out = Files {
        packs: vec![vec![]; K + 2],
        root: vec![],
        routes: vec![],
    };
    for (i, slice) in rows.as_chunks::<SLOTS>().0.iter().enumerate() {
        let b = segment(domain, epoch, slice, i * SLOTS, &mut previous)?;
        require(b.root.len() == ROOT)?;
        out.root.extend(b.root);
        out.routes.extend(b.routes);
        for (to, part) in out.packs.iter_mut().zip(b.packs) {
            to.extend(part);
        }
    }
    Ok(out)
}

struct Part<'a> {
    root: &'a [u8],
    start: usize,
    size: usize,
    keys: usize,
    table: usize,
}

impl Part<'_> {
    fn digest(&self, role: usize) -> &[u8] {
        let at = INDEX + SLOTS / 2 + role * 32;
        &self.root[at..at + 32]
    }
    fn recover(&self, contents: &[(usize, Vec<u8>)], routes: &[u8]) -> Result<Vec<u8>> {
        for (role, bytes) in contents {
            require(sum(&bytes[self.start..self.start + self.size]) == self.digest(*role))?;
        }
        require(sum(&routes[self.keys..self.keys + self.table]) == self.digest(K + 2))?;
        let mut raw = Vec::with_capacity(self.size * K);
        for start in (self.start..self.start + self.size).step_by(PAGE) {
            let slices = contents
                .iter()
                .map(|(r, p)| (*r, &p[start..start + PAGE]))
                .collect::<Vec<_>>();
            for role in 0..K {
                if let Some((_, page)) = slices.iter().find(|(i, _)| *i == role) {
                    raw.extend_from_slice(page);
                } else {
                    raw.extend(
                        codec::systematic(K, role, &slices[..K], PAGE).ok_or(Failure::Corrupt)?,
                    );
                }
            }
        }
        Ok(raw)
    }
}

impl PinSet<'_> {
    pub fn open(&self, dir: &Path, missing: u8, patches: bool) -> Result<Volume> {
        self.acquire(dir, missing, patches, true)
    }

    fn acquire(&self, dir: &Path, missing: u8, patches: bool, direct: bool) -> Result<Volume> {
        if missing.count_ones() > 2 || missing >> 5 != 0 {
            return Err(Failure::Unavailable);
        }
        require((1..=LIMIT).contains(&self.generations) && self.epoch > 0)?;
        let copy = missing.trailing_ones() as usize;
        let dir = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        let (_, _, root) = checked(&dir.join(format!("{copy}.root")), self.generations * ROOT)?;
        require(hash(&root) == self.root_sha256)?;
        let mut parts = vec![];
        let (mut start, mut keys) = (0, 0);
        for header in root.as_chunks::<ROOT>().0 {
            require(
                &header[..8] == MAGIC
                    && header[8..16] == self.epoch.to_le_bytes()
                    && header[16..32] == self.domain.0
                    && header[32] == K as u8
                    && header[33..35] == (SLOTS as u16).to_le_bytes(),
            )?;
            let writes = u16::from_le_bytes([header[35], header[36]]) as usize;
            let meta = u32::from_le_bytes(header[37..41].try_into().expect("header")) as usize;
            require(writes > 0 && writes <= SLOTS * 4 && meta <= 2 << 20)?;
            let size = (writes * N + meta).div_ceil(K * PAGE) * PAGE;
            let table = (header[HEAD..INDEX]
                .iter()
                .map(|b| b.count_ones() as usize)
                .sum::<usize>()
                * N)
                .next_multiple_of(PAGE);
            require(table > 0)?;
            parts.push(Part {
                root: header,
                start,
                size,
                keys,
                table,
            });
            start += size;
            keys += table;
        }
        let mut alignment = None;
        let (index, table) = Holder::open(
            dir.join(format!("{copy}.keys")),
            copy,
            keys,
            &mut alignment,
            direct,
        )?;
        let mut packs = vec![];
        let mut contents = vec![];
        for role in 0..K + 2 {
            if missing & (1 << role) != 0 {
                continue;
            }
            let (p, raw) = Holder::open(
                dir.join(format!("{role}.pack")),
                role,
                start,
                &mut alignment,
                direct,
            )?;
            contents.push((role, raw));
            packs.push(p);
        }
        let mut previous = Prev::new();
        let mut ids = BTreeSet::new();
        let mut directory = vec![];
        for (i, part) in parts.into_iter().enumerate() {
            let raw = part.recover(&contents, &table)?;
            let source = unpack(&part.root[..HEAD], self.domain, &raw, i * SLOTS)?;
            let rows: Vec<Row> = serde_json::from_slice(&source).map_err(|_| Failure::Corrupt)?;
            require(rows.iter().all(|r| ids.insert(r.0.id)))?;
            let rebuilt = segment(self.domain, self.epoch, &rows, i * SLOTS, &mut previous)?;
            require(
                rebuilt.root == part.root
                    && rebuilt.routes == table[part.keys..part.keys + part.table],
            )?;
            directory::append(&mut directory, &part, &rows, patches)?;
        }
        let out = Volume {
            packs,
            index,
            directory,
            count: self.generations,
            alignment,
        };
        out.check()?;
        Ok(out)
    }
}

pub struct Selection {
    pub document: Option<Document>,
    pub data: [u64; 5],
    pub key_reads: u64,
    pub considered: usize,
}

impl Volume {
    pub fn description(&self) -> &[u8] {
        &self.directory
    }
    pub fn alignment(&self) -> Option<Alignment> {
        self.alignment
    }
    fn check(&self) -> Result<()> {
        self.index.check()?;
        self.packs.iter().try_for_each(Holder::check)
    }

    pub fn point(&self, key: u8, cut: u64, select: Select, access: Access) -> Result<Selection> {
        if cut > (self.count * SLOTS) as u64
            || !matches!(select, Select::Latest | Select::Effective(_))
        {
            return Err(Failure::Invalid);
        }
        self.check()?;
        let mut best = None;
        let mut bill = Audit::default();
        let mut considered = 0;
        let mut offset = 0;
        for first in (0..cut as usize).step_by(SLOTS).rev() {
            let map = directory::at(&self.directory, first / SLOTS);
            considered += 1;
            if let Some(hit) = map.find(
                &self.index,
                first,
                (key, cut as usize, select),
                access,
                &mut bill,
            )? {
                if best.is_none_or(|prior| hit > prior) {
                    best = Some(hit);
                    offset = first;
                }
                if select == Select::Latest || select == Select::Effective(hit.0) {
                    break;
                }
            }
        }
        let document = if let Some((_, slot, j, time)) = best {
            let map = directory::at(&self.directory, offset / SLOTS);
            let (b, _) = read::read_slot(
                &self.packs,
                K,
                map.location(slot - offset - 1, j)?,
                access,
                &mut bill,
            )?;
            verify(map.head(), &label(slot, j), &b)?;
            let d = decode(slot, j, &b)?;
            require(d.key == key && d.time == time)?;
            Some(d)
        } else {
            None
        };
        self.check()?;
        Ok(Selection {
            document,
            data: bill.data,
            key_reads: bill.routes,
            considered,
        })
    }
}
