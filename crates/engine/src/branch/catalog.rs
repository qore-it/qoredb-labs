use super::{BranchCut, BranchInfo, BranchList, BranchOrder, BranchVersion, MAIN, MAX_DEPTH};
use crate::error::StorageResult;
use crate::frame::{self, RuleCompression};
use crate::schema::{self, BRANCH_KEY, METADATA};
use crate::types::validate_id;
use crate::{Error, Result, Store, StoreId, StoreInfo, Version, VersionId, require_health};
use redb::{
    ReadTransaction, ReadableDatabase, ReadableTableMetadata, TableDefinition, TableError,
    WriteTransaction,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::Read;
use std::ops::Bound::{Excluded, Unbounded};

const NAMES: TableDefinition<&str, &[u8]> = TableDefinition::new("qoredb.branch.v1.names");
#[cfg(test)]
mod tests;
pub(super) const FRAMES: TableDefinition<(u64, u64), &[u8]> =
    TableDefinition::new("qoredb.branch.v1.frames");
pub(super) const VERSIONS: TableDefinition<(u64, &str, u64), u16> =
    TableDefinition::new("qoredb.branch.v1.history");
pub(super) const TIMES: TableDefinition<(u64, &str, i64, u64), u16> =
    TableDefinition::new("qoredb.branch.v1.time");
pub(super) const DECISIONS: TableDefinition<(u64, &str), &[u8]> =
    TableDefinition::new("qoredb.branch.v1.requests");

pub(super) fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    frame::pack(&frame::canonical(value)?, &RuleCompression)
}

pub(super) fn decode<T: DeserializeOwned>(raw: &[u8]) -> Result<T> {
    serde_json::from_slice(&frame::unpack(raw)?)
        .map_err(|_| Error::Corrupt("invalid branch record"))
}

pub(super) fn add(n: u64, increment: u64) -> Result<u64> {
    n.checked_add(increment)
        .ok_or(Error::Limit("branch counter exhausted"))
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Header {
    store: StoreId,
    branches: u64,
    pub frames: u64,
    pub versions: u64,
    pub timed: u64,
    pub decisions: u64,
    pub payload_bytes: u64,
    pub frame_bytes: u64,
}

impl Header {
    pub fn serial(self) -> Result<u64> {
        add(self.branches, self.decisions)
    }

    pub fn next(self, main: u64) -> Result<BranchOrder> {
        Ok(BranchOrder {
            main,
            serial: add(self.serial()?, 1)?,
        })
    }

    pub fn save(&self, writer: &WriteTransaction, info: &BranchInfo) -> Result<()> {
        let replaced = writer
            .open_table(NAMES)
            .storage()?
            .insert(info.name.as_str(), encode(info)?.as_slice())
            .storage()?
            .is_some();
        let updating = info.created.serial < self.serial()?;
        if replaced != updating {
            return Err(Error::Corrupt("unexpected branch registration"));
        }
        writer
            .open_table(METADATA)
            .storage()?
            .insert(BRANCH_KEY, encode(self)?.as_slice())
            .storage()?;
        Ok(())
    }
}

pub(crate) fn check_registry(tx: &ReadTransaction, main: StoreInfo) -> Result<()> {
    header(tx, main).map(|_| ())
}

fn header(tx: &ReadTransaction, main: StoreInfo) -> Result<Header> {
    let meta = tx.open_table(METADATA).storage()?;
    let Some(bytes) = meta.get(BRANCH_KEY).storage()? else {
        if !matches!(tx.open_table(NAMES), Err(TableError::TableDoesNotExist(_))) {
            return Err(Error::Corrupt("missing branch registry header"));
        }
        return Ok(Header {
            store: main.store_id,
            branches: 0,
            frames: 0,
            versions: 0,
            timed: 0,
            decisions: 0,
            payload_bytes: 0,
            frame_bytes: 0,
        });
    };
    let h: Header = decode(bytes.value())?;
    if h.store != main.store_id
        || h.branches == 0
        || h.frames > h.decisions
        || h.frames > h.versions
        || h.timed > h.versions
        || (h.frames == 0) != (h.frame_bytes == 0)
        || (h.frames == 0 && h.payload_bytes != 0)
        || tx.open_table(NAMES).storage()?.len().storage()? != h.branches
        || tx.open_table(FRAMES).storage()?.len().storage()? != h.frames
        || tx.open_table(VERSIONS).storage()?.len().storage()? != h.versions
        || tx.open_table(TIMES).storage()?.len().storage()? != h.timed
        || tx.open_table(DECISIONS).storage()?.len().storage()? != h.decisions
        || tx.open_table(schema::HISTORY).storage()?.len().storage()? != main.events
    {
        return Err(Error::Corrupt("incomplete branch registry or indexes"));
    }
    Ok(h)
}

pub(super) struct Layer {
    pub name: String,
    pub id: StoreId,
    pub serial: u64,
    pub start: u64,
    pub through: u64,
}

pub(crate) struct Snapshot {
    pub(crate) read: ReadTransaction,
    main_frames: std::cell::OnceCell<crate::partition::Frames>,
    tier: Option<crate::tier::Tier>,
    pub(crate) cut: BranchCut,
    pub(super) main: StoreInfo,
    pub(super) header: Header,
    pub(super) layers: Vec<Layer>,
    pub(super) target: Option<BranchInfo>,
}

fn validate_info(
    read: &ReadTransaction,
    bytes: &[u8],
    name: &str,
    main: StoreInfo,
    h: Header,
) -> Result<BranchInfo> {
    let info: BranchInfo = decode(bytes)?;
    if info.name != name
        || name == MAIN
        || validate_id(name).is_err()
        || info.store_id != main.store_id
        || info.branch_id == main.store_id
        || info.parent.store_id != main.store_id
        || info.parent.branch_id == info.branch_id
        || info.created.main > main.head
        || !(1..=h.serial()?).contains(&info.created.serial)
        || !(1..=MAX_DEPTH).contains(&info.depth)
        || info.head < info.parent.sequence
        || info.own_events > h.versions
        || info.own_payload_bytes > h.payload_bytes
        || info.own_frame_bytes > h.frame_bytes
        || info.head - info.parent.sequence > info.own_events
        || (info.head == info.parent.sequence) != (info.own_events == 0)
        || (info.own_events == 0) != (info.own_frame_bytes == 0)
    {
        return Err(Error::Corrupt("invalid branch identity, ancestry or head"));
    }
    let key = info.created.serial;
    let frames = read.open_table(FRAMES).storage()?;
    let mut range = frames.range((key, 0)..=(key, u64::MAX)).storage()?;
    let last = range
        .next_back()
        .transpose()
        .storage()?
        .map(|(k, _)| k.value().1);
    if last != (info.head > info.parent.sequence).then_some(info.head) {
        return Err(Error::Corrupt("branch head and authority disagree"));
    }
    Ok(info)
}

fn find(
    read: &ReadTransaction,
    name: &str,
    main: StoreInfo,
    h: Header,
) -> Result<Option<BranchInfo>> {
    if h.branches == 0 {
        return Ok(None);
    }
    let table = read.open_table(NAMES).storage()?;
    table
        .get(name)
        .storage()?
        .map(|r| validate_info(read, r.value(), name, main, h))
        .transpose()
}

impl Snapshot {
    pub(super) fn main_frames(&self) -> Result<&crate::partition::Frames> {
        if let Some(frames) = self.main_frames.get() {
            return Ok(frames);
        }
        let frames = crate::partition::Frames::open(&self.read, self.tier.as_ref())?;
        Ok(self.main_frames.get_or_init(|| frames))
    }

    pub(super) fn open(db: &Store, name: &str, at: Option<u64>) -> Result<Self> {
        db.check_branch_store()?;
        validate_id(name)?;
        let read = db.db.begin_read().storage()?;
        let main = schema::read_info(&read)?;
        let header = header(&read, main)?;
        let target = if name == MAIN {
            None
        } else {
            Some(find(&read, name, main, header)?.ok_or(Error::Invalid("unknown branch"))?)
        };
        let (branch_id, head) = target
            .as_ref()
            .map_or((main.store_id, main.head), |b| (b.branch_id, b.head));
        let sequence = at.unwrap_or(head);
        if sequence > head {
            return Err(Error::Invalid("branch cut is in the future"));
        }
        let cut = BranchCut {
            store_id: main.store_id,
            branch: name.into(),
            branch_id,
            sequence,
        };
        let mut layers = Vec::new();
        let mut current = target.clone();
        let mut through = sequence;
        while let Some(b) = current {
            layers.push(Layer {
                name: b.name,
                id: b.branch_id,
                serial: b.created.serial,
                start: b.parent.sequence,
                through,
            });
            through = through.min(b.parent.sequence);
            let p = b.parent;
            if p.branch == MAIN {
                if b.depth != 1 || p.branch_id != main.store_id || p.sequence > b.created.main {
                    return Err(Error::Corrupt("invalid main fork point"));
                }
                break;
            }
            let parent = find(&read, &p.branch, main, header)?
                .ok_or(Error::Corrupt("missing branch ancestor"))?;
            if parent.depth + 1 != b.depth
                || p.branch_id != parent.branch_id
                || p.sequence > parent.head
                || parent.created >= b.created
                || parent.created.serial >= b.created.serial
            {
                return Err(Error::Corrupt("invalid branch lineage"));
            }
            current = Some(parent);
        }
        layers.push(Layer {
            name: MAIN.into(),
            id: main.store_id,
            serial: 0,
            start: 0,
            through,
        });
        Ok(Self {
            read,
            main_frames: Default::default(),
            tier: db.tier.clone(),
            cut,
            main,
            header,
            layers,
            target,
        })
    }

    pub(crate) fn at(db: &Store, cut: &BranchCut) -> Result<Self> {
        let snapshot = Self::open(db, &cut.branch, Some(cut.sequence))?;
        snapshot.check(cut)?;
        Ok(snapshot)
    }

    pub(super) fn check(&self, cut: &BranchCut) -> Result<()> {
        if self.cut.store_id != cut.store_id
            || self.cut.branch_id != cut.branch_id
            || self.cut.branch != cut.branch
            || cut.sequence > self.cut.sequence
        {
            return Err(Error::Invalid(
                "cut belongs to another store, branch or future",
            ));
        }
        Ok(())
    }

    pub(super) fn layer(&self, seq: u64) -> Result<&Layer> {
        self.layers
            .iter()
            .find(|l| seq > l.start && seq <= l.through)
            .ok_or(Error::Corrupt("branch position has no origin"))
    }

    pub(crate) fn label(&self, version: Version) -> Result<BranchVersion> {
        let owner = self.layer(version.id.transaction)?;
        let origin = |v: VersionId| self.layer(v.transaction).map(|l| l.name.clone());
        Ok(BranchVersion {
            origin: owner.name.clone(),
            origin_id: owner.id,
            predecessor_origin: version.predecessor.map(origin).transpose()?,
            prior_live_origin: version.prior_live.map(origin).transpose()?,
            version,
        })
    }
}

impl Store {
    fn check_branch_store(&self) -> Result<()> {
        if self.extents.is_some() {
            return Err(Error::Unsupported("forks require a one-file store"));
        }
        Ok(())
    }

    pub fn branch_pin(&self, name: &str, at: Option<u64>) -> Result<BranchCut> {
        self.observe(|| Ok(Snapshot::open(self, name, at)?.cut))
    }

    /// Fork by reference. Repeating the identical name and parent cannot rewind a branch.
    pub fn fork(&mut self, name: &str, base: &BranchCut) -> Result<BranchInfo> {
        validate_id(name)?;
        if name == MAIN {
            return Err(Error::Invalid("main is reserved"));
        }
        crate::observe_health(&self.poisoned, || {
            let view = Snapshot::at(self, base)?;
            let mut h = view.header;
            if let Some(prior) = find(&view.read, name, view.main, h)? {
                if prior.parent == *base {
                    require_health(&self.poisoned)?;
                    return Ok(prior);
                }
                return Err(Error::Invalid(
                    "branch name already has a different fork point",
                ));
            }
            let depth = view.target.as_ref().map_or(1, |b| b.depth + 1);
            if depth > MAX_DEPTH {
                return Err(Error::Limit("branch ancestry exceeds 16 levels"));
            }
            let mut id = [0; 16];
            std::fs::File::open("/dev/urandom")?.read_exact(&mut id)?;
            let info = BranchInfo {
                name: name.to_owned(),
                store_id: base.store_id,
                branch_id: StoreId(id),
                parent: base.clone(),
                created: h.next(view.main.head)?,
                depth,
                head: base.sequence,
                own_events: 0,
                own_payload_bytes: 0,
                own_frame_bytes: 0,
            };
            drop(view);
            let tx = self.begin_write()?;
            if h.branches == 0
                && (tx.open_table(FRAMES).storage()?.len().storage()? != 0
                    || tx.open_table(VERSIONS).storage()?.len().storage()? != 0
                    || tx.open_table(TIMES).storage()?.len().storage()? != 0
                    || tx.open_table(DECISIONS).storage()?.len().storage()? != 0)
            {
                return Err(Error::Corrupt("orphaned branch records"));
            }
            h.branches = add(h.branches, 1)?;
            h.save(&tx, &info)?;
            self.publish_branch(tx)?;
            Ok(info)
        })
    }

    pub fn branches(&self, after: Option<&str>, rows: usize) -> Result<BranchList> {
        self.check_branch_store()?;
        if let Some(key) = after {
            validate_id(key)?;
        }
        if !(1..=256).contains(&rows) {
            return Err(Error::Invalid("branch list needs 1..=256 rows"));
        }
        self.observe(|| {
            let read = self.db.begin_read().storage()?;
            let main = schema::read_info(&read)?;
            let h = header(&read, main)?;
            let mut page = BranchList {
                inventory: super::BranchInventory {
                    store_id: main.store_id,
                    main_head: main.head,
                    named_branches: h.branches,
                    branch_transactions: h.frames,
                    branch_decisions: h.decisions,
                    events: add(main.events, h.versions)?,
                    logical_payload_bytes: add(main.logical_payload_bytes, h.payload_bytes)?,
                    stored_frame_bytes: add(main.stored_frame_bytes, h.frame_bytes)?,
                },
                items: Vec::new(),
                next: None,
            };
            if h.branches != 0 {
                let table = read.open_table(NAMES).storage()?;
                for row in table
                    .range::<&str>((after.map_or(Unbounded, Excluded), Unbounded))
                    .storage()?
                {
                    let (key, value) = row.storage()?;
                    if page.items.len() == rows {
                        page.next = page.items.last().map(|b| b.name.clone());
                        break;
                    }
                    page.items
                        .push(validate_info(&read, value.value(), key.value(), main, h)?);
                }
            }
            Ok(page)
        })
    }

    pub(super) fn publish_branch(&self, tx: WriteTransaction) -> Result<()> {
        require_health(&self.poisoned)?;
        #[cfg(test)]
        super::crash::reach(false);
        tx.commit()
            .map_err(|e| Error::OutcomeUnknown(e.to_string()))?;
        #[cfg(test)]
        super::crash::reach(true);
        if require_health(&self.poisoned).is_err() {
            return Err(Error::OutcomeUnknown(
                "concurrent audit failure during branch commit".into(),
            ));
        }
        Ok(())
    }
}
