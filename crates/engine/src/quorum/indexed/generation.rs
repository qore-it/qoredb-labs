//! Reversible cold encodings of one continuing, already decided generated history.
use super::*;
use crate::{
    VersionId,
    handoff::branches::{Edit, Write},
    tier::domains::codec,
};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

mod format;
mod live;
mod scan;
pub use scan::{Scan, Selection};
#[cfg(test)]
mod tests;
pub use live::{Archive, Bill, Probe, Round};

const SIZE: usize = 472;
const PER_PAGE: usize = 8;
const TAIL: usize = PAGE - SIZE * PER_PAGE;
type Hash = [u8; 32];
type Row = (tx::Input, Decision);
type Prev = BTreeMap<u8, VersionId>;

fn sum(raw: &[u8]) -> Hash {
    Sha256::digest(raw).into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Dense,
    Aligned,
    Slack,
}

impl Layout {
    fn start(self, i: usize) -> usize {
        match self {
            Self::Dense => i * SIZE,
            _ => i / PER_PAGE * PAGE + i % PER_PAGE * SIZE,
        }
    }
    fn pages(self, n: usize) -> usize {
        match self {
            Self::Dense => (n * SIZE).div_ceil(PAGE),
            _ => n.div_ceil(PER_PAGE),
        }
    }
}

/// One term, policy zero, main branch, fixed-width puts, no mutation after capture.
pub struct Series {
    config: Config,
    term: u64,
    head: Head,
    history: Vec<Row>,
    ids: BTreeSet<u64>,
}

impl Series {
    pub fn new(config: Config, term: u64) -> Result<Self> {
        config.check()?;
        if config.design != Design::Complete || term == 0 {
            return Err(Failure::Invalid);
        }
        Ok(Self {
            config,
            term,
            head: Head::initial(config.domain),
            history: vec![],
            ids: BTreeSet::new(),
        })
    }

    pub fn tip(&self) -> &Head {
        &self.head
    }

    pub fn canonical(&self) -> Result<Vec<u8>> {
        canonical(&self.history)
    }

    pub fn append(&mut self, member: u8, trace: &[(Packet, Response)]) -> Result<()> {
        if member >= 2 {
            return Err(Failure::Invalid);
        }
        let windows = checked_windows(self.config, self.term, member, &self.head, trace)?;
        let mut head = self.head.clone();
        let mut rows = vec![];
        let mut fresh = BTreeSet::new();
        for (inputs, batch, tip) in windows {
            require(
                inputs.len() == WIDTH
                    && batch.reused == [false; WIDTH]
                    && batch.outcomes.len() == WIDTH,
            )?;
            let before = head.slot;
            for (t, d) in inputs.iter().zip(&batch.outcomes) {
                t.check()?;
                let pin = &t.base.cut;
                if t.actor != 0
                    || t.base.branch != 0
                    || t.base.policy != 0
                    || pin.domain != self.config.domain
                    || pin.through > before
                    || pin.checkpoint != pin.through + 2
                    || !fresh.insert(t.id)
                    || self.ids.contains(&t.id)
                    || t.writes
                        .iter()
                        .any(|w| !matches!(&w.edit,Edit::Put(s) if s.len()==SIZE))
                {
                    return Err(Failure::Invalid);
                }
                let committed = d.verdict == Verdict::Committed;
                require(d.verdict != Verdict::Policy && (!committed || !t.writes.is_empty()))?;
                require(d.verdict != Verdict::ReadOnly || t.writes.is_empty())?;
                head = head.advance_link(&service::staged::address(t)?, d.verdict)?;
                require(
                    d.receipt
                        == Receipt {
                            store_id: self.config.domain,
                            sequence: head.slot,
                            events: if committed { t.writes.len() as u16 } else { 0 },
                        },
                )?;
                rows.push((t.clone(), *d));
            }
            require(head == *tip)?;
        }
        if head.slot > 65_536 {
            return Err(Failure::Limit);
        }
        self.history.extend(rows);
        self.ids.extend(fresh);
        self.head = head;
        Ok(())
    }

    pub fn pack(
        &self,
        layout: Layout,
        k: usize,
        epoch: u64,
        positions: usize,
    ) -> Result<Vec<Bundle>> {
        if !(1..=4).contains(&k)
            || epoch == 0
            || !(WIDTH..=1536).contains(&positions)
            || self.history.is_empty()
            || !positions.is_multiple_of(WIDTH)
            || !self.history.len().is_multiple_of(positions)
        {
            return Err(Failure::Limit);
        }
        let mut prior = Prev::new();
        self.history
            .chunks(positions)
            .enumerate()
            .map(|(i, rows)| {
                let first = i * positions;
                let mut f = format::Streams::default();
                for (input, decision) in rows {
                    f.push(input, *decision, &mut prior)?;
                }
                let meta = f.meta.len();
                let writes = f.values.len() / SIZE;
                let body = f.join(layout);
                let mut packs =
                    vec![Vec::with_capacity(body.len().div_ceil(k * PAGE) * PAGE); k + 2];
                for stripe in body.chunks(k * PAGE) {
                    let mut shuffled = vec![0; k * PAGE];
                    for (n, &b) in stripe.iter().enumerate() {
                        shuffled[n % PAGE * k + n / PAGE] = b;
                    }
                    for (role, p) in packs.iter_mut().enumerate() {
                        if k == 1 {
                            p.extend_from_slice(stripe);
                        } else {
                            p.extend(codec::encode(k, role, &shuffled));
                        }
                    }
                }
                let mut seal = Seal {
                    domain: self.config.domain,
                    layout,
                    epoch,
                    k,
                    first,
                    positions,
                    writes,
                    meta,
                    bytes: body.len(),
                    rows: sum(&canonical(&rows)?),
                    digest: [0; 32],
                };
                let mut root = seal.header();
                for p in &packs {
                    root.extend(sum(p));
                    for page in p.as_chunks::<PAGE>().0 {
                        root.extend(sum(page));
                    }
                }
                seal.digest = sum(&root);
                Ok(Bundle { seal, root, packs })
            })
            .collect()
    }
}

pub struct Bundle {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub seal: Seal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seal {
    domain: StoreId,
    layout: Layout,
    epoch: u64,
    k: usize,
    first: usize,
    positions: usize,
    writes: usize,
    meta: usize,
    bytes: usize,
    rows: Hash,
    digest: Hash,
}

impl Seal {
    fn header(&self) -> Vec<u8> {
        let mut raw = b"QDBVAL01".to_vec();
        raw.extend(self.epoch.to_le_bytes());
        raw.extend(self.domain.0);
        raw.extend([self.layout as u8, self.k as u8]);
        raw.extend((self.first as u64).to_le_bytes());
        for n in [self.positions, self.writes, self.meta, self.bytes] {
            raw.extend((n as u32).to_le_bytes());
        }
        raw.extend(self.rows);
        raw
    }
}
