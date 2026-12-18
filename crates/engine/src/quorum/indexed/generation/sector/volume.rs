//! One externally selected, ordered set of guarded segments. Not a publication mechanism.
use super::{live::Holder, mount::custody::checked, *};

mod chain;
mod columns;
mod directory;
pub mod fence;
mod prefix;
pub use chain::{Chain, Routed};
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
    root_digest: Hash,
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
    fn validate(&self, contents: &[(usize, Vec<u8>)], routes: &[u8]) -> Result<()> {
        for (role, bytes) in contents {
            require(sum(&bytes[self.start..self.start + self.size]) == self.digest(*role))?;
        }
        require(sum(&routes[self.keys..self.keys + self.table]) == self.digest(K + 2))
    }

    fn recover(&self, contents: &[(usize, Vec<u8>)], routes: &[u8]) -> Result<Vec<u8>> {
        self.validate(contents, routes)?;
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

struct Physical<'a> {
    parts: Vec<Part<'a>>,
    index: Holder,
    table: Vec<u8>,
    packs: Vec<Holder>,
    contents: Vec<(usize, Vec<u8>)>,
    alignment: Option<Alignment>,
}

#[derive(Clone, Copy)]
struct Location<'a> {
    base: &'a Path,
    banks: Option<(usize, u8)>,
}

impl<'a> Location<'a> {
    fn flat(base: &'a Path) -> Self {
        Self { base, banks: None }
    }
    fn bank(base: &'a Path, volume: usize, bits: u8) -> Self {
        Self {
            base,
            banks: Some((volume, bits)),
        }
    }
    fn role(self, r: usize) -> std::path::PathBuf {
        match self.banks {
            None => self.base.to_owned(),
            Some((i, bits)) => self.base.join(format!("{i}-{r}-{}", (bits >> r) & 1)),
        }
    }
}

impl PinSet<'_> {
    pub fn open(&self, dir: &Path, missing: u8, patches: bool) -> Result<Volume> {
        self.acquire(dir, missing, patches, true)
    }

    fn acquire(&self, dir: &Path, missing: u8, patches: bool, direct: bool) -> Result<Volume> {
        let root = self.read_root(dir, missing, self.generations)?;
        require(hash(&root) == self.root_sha256)?;
        let dir = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        self.restore(
            Location::flat(&dir),
            &root,
            missing,
            direct,
            &mut Carry::new(patches, false),
        )
    }

    fn read_root(&self, dir: &Path, missing: u8, count: usize) -> Result<Vec<u8>> {
        if missing.count_ones() > 2 || missing >> 5 != 0 {
            return Err(Failure::Unavailable);
        }
        require((1..=LIMIT).contains(&self.generations) && self.epoch > 0)?;
        let copy = missing.trailing_ones() as usize;
        let dir = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        let (_, _, root) = checked(&dir.join(format!("{copy}.root")), count * ROOT)?;
        Ok(root)
    }

    fn layout<'a>(&self, root: &'a [u8]) -> Result<(Vec<Part<'a>>, usize, usize)> {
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
        Ok((parts, start, keys))
    }

    fn physical<'a>(
        &self,
        at: Location<'_>,
        root: &'a [u8],
        missing: u8,
        direct: bool,
    ) -> Result<Physical<'a>> {
        let copy = missing.trailing_ones() as usize;
        let (parts, start, keys) = self.layout(root)?;
        let mut alignment = None;
        let (index, table) = Holder::open(
            at.role(copy).join(format!("{copy}.keys")),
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
                at.role(role).join(format!("{role}.pack")),
                role,
                start,
                &mut alignment,
                direct,
            )?;
            contents.push((role, raw));
            packs.push(p);
        }
        Ok(Physical {
            parts,
            index,
            table,
            packs,
            contents,
            alignment,
        })
    }

    fn restore(
        &self,
        at: Location<'_>,
        root: &[u8],
        missing: u8,
        direct: bool,
        carry: &mut Carry,
    ) -> Result<Volume> {
        let Physical {
            parts,
            index,
            table,
            packs,
            contents,
            alignment,
        } = self.physical(at, root, missing, direct)?;
        let mut directory = vec![];
        for part in parts {
            let raw = part.recover(&contents, &table)?;
            let source = unpack(&part.root[..HEAD], self.domain, &raw, carry.first)?;
            let rows: Vec<Row> = serde_json::from_slice(&source).map_err(|_| Failure::Corrupt)?;
            require(rows.iter().all(|r| carry.ids.insert(r.0.id)))?;
            let rebuilt = segment(
                self.domain,
                self.epoch,
                &rows,
                carry.first,
                &mut carry.previous,
            )?;
            require(
                rebuilt.root == part.root
                    && rebuilt.routes == table[part.keys..part.keys + part.table],
            )?;
            directory::append(&mut directory, &part, &rows, carry.patches, carry.columns)?;
            if let Some(keys) = carry.summaries.last_mut() {
                for (t, d) in &rows {
                    if d.verdict == Verdict::Committed {
                        keys.extend(t.writes.iter().map(|w| (w.key, w.time as i32)));
                    }
                }
            }
            carry.first += rows.len();
        }
        let out = Volume {
            packs,
            index,
            directory,
            count: root.len() / ROOT,
            alignment,
            root_digest: sum(root),
        };
        out.check()?;
        Ok(out)
    }
}

struct Carry {
    first: usize,
    previous: Prev,
    ids: BTreeSet<u64>,
    patches: bool,
    columns: bool,
    summaries: Vec<BTreeSet<(u8, i32)>>,
}

impl Carry {
    fn new(patches: bool, columns: bool) -> Self {
        Self {
            first: 0,
            previous: Prev::new(),
            ids: BTreeSet::new(),
            patches,
            columns,
            summaries: vec![],
        }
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
        let mut bill = Audit::default();
        let mut considered = 0;
        let best = self.locate(
            0,
            (key, cut as usize, select),
            access,
            &mut bill,
            &mut considered,
        )?;
        let document = best
            .map(|hit| self.document(key, hit, access, &mut bill))
            .transpose()?;
        self.check()?;
        Ok(Selection {
            document,
            data: bill.data,
            key_reads: bill.routes,
            considered,
        })
    }

    fn locate(
        &self,
        base: usize,
        query: (u8, usize, Select),
        access: Access,
        bill: &mut Audit,
        considered: &mut usize,
    ) -> Result<Option<directory::Hit>> {
        let mut best = None;
        let (key, cut, select) = query;
        let end = cut.min(base + self.count * SLOTS);
        for step in (0..end.saturating_sub(base)).step_by(SLOTS).rev() {
            let first = base + step;
            let map = directory::at(&self.directory, step / SLOTS);
            *considered += 1;
            if let Some(hit) = map.find(&self.index, first, (key, end, select), access, bill)? {
                if best.is_none_or(|prior| hit > prior) {
                    best = Some(hit);
                }
                if select == Select::Latest || select == Select::Effective(hit.0) {
                    break;
                }
            }
        }
        Ok(best)
    }

    fn document(
        &self,
        key: u8,
        (_, slot, j, time): directory::Hit,
        access: Access,
        bill: &mut Audit,
    ) -> Result<Document> {
        let map = directory::at(&self.directory, (slot - 1) / SLOTS % self.count);
        let (b, _) = read::read_slot(
            &self.packs,
            K,
            map.location((slot - 1) % SLOTS, j)?,
            access,
            bill,
        )?;
        verify(map.head(), &label(slot, j), &b)?;
        let d = decode(slot, j, &b)?;
        require(d.key == key && d.time == time)?;
        Ok(d)
    }
}
