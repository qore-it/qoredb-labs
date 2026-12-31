use super::{
    BAD, CACHE, LIMIT, Reply, digest, ensure, issue,
    rows::{self, Row},
};
use crate::{
    Cut, Error, RecoveryMode, Result, STORE_FILE, Store, begin_write, builder, error::StorageResult,
};
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

const CELLS: TableDefinition<&str, &[u8]> = TableDefinition::new("mooring.images");
const CURSOR: TableDefinition<u8, &[u8]> = TableDefinition::new("mooring.applied");
const MAX: usize = 256 << 10;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Tip {
    pub base: String,
    pub n: u64,
    pub hash: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    prior: Tip,
    rows: Vec<Row>,
}

fn encoded(value: &impl Serialize) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(value).storage()?;
    ensure(data.len() <= MAX, Error::Limit("postimage bytes"))?;
    Ok(data)
}

fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|_| BAD)
}

fn publish(dir: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    let staged = dir.join("unpublished");
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staged)?;
    out.write_all(bytes)?;
    out.sync_all()?;
    fs::rename(staged, dir.join(name))?;
    File::open(dir)?.sync_all()?;
    ensure(read(dir, name)? == bytes, BAD)
}

fn read(dir: &Path, name: &str) -> Result<Vec<u8>> {
    crate::backup::read_bounded(&dir.join(name), MAX as u64)
}

fn part(n: u64) -> String {
    format!("row-{n}")
}

pub(super) struct Gate {
    pub tip: Tip,
    pub queue: PathBuf,
    pub witness: PathBuf,
    pub bytes: u64,
    pub peak_bytes: usize,
    pub witness_bytes: u64,
    pub replies: Vec<Reply>,
    blocked: bool,
}

impl Gate {
    pub fn new(root: &Path, base: &str) -> Result<Self> {
        let queue = root.join("queue");
        let witness = root.join("witness");
        fs::create_dir(&queue)?;
        fs::create_dir(&witness)?;
        File::open(root)?.sync_all()?;
        let tip = Tip {
            base: base.to_owned(),
            n: 0,
            hash: base.to_owned(),
        };
        publish(&witness, "latest", &encoded(&tip)?)?;
        Ok(Self {
            tip,
            queue,
            witness,
            bytes: 0,
            peak_bytes: 0,
            witness_bytes: 0,
            replies: vec![],
            blocked: false,
        })
    }

    pub fn submit(&mut self, db: &mut Store, old: Cut, last: u64, applied: u64) -> Result<Tip> {
        ensure(!self.blocked, Error::NeedsRecovery)?;
        let debt = self.tip.n.checked_sub(applied).ok_or(BAD)?;
        ensure(debt < LIMIT, Error::Limit("archive backpressure"))?;
        self.blocked = true;
        let n = self.tip.n.checked_add(1).ok_or(BAD)?;
        let reply = issue(db, old, n, last, &self.replies)?;
        let rows = rows::capture(db, &reply)?;
        let payload = encoded(&Batch {
            prior: self.tip.clone(),
            rows,
        })?;
        let tip = Tip {
            base: self.tip.base.clone(),
            n,
            hash: digest(&payload),
        };
        publish(&self.queue, &part(n), &payload)?;
        let marker = encoded(&tip)?;
        publish(&self.witness, "latest", &marker)?;
        self.bytes += payload.len() as u64;
        self.peak_bytes = self.peak_bytes.max(payload.len());
        self.witness_bytes += marker.len() as u64;
        self.replies.push(reply);
        self.blocked = false;
        self.tip = tip.clone();
        Ok(tip)
    }
}

pub(super) struct Overlay {
    db: Database,
    pub cursor: Tip,
    pub rows: u64,
}

impl Overlay {
    pub fn new(root: &Path, initial: Tip) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.join("overlay"))?;
        let db = builder(CACHE)?.create_file(file).storage()?;
        let tx = begin_write(&db, RecoveryMode::Scan)?;
        tx.open_table(CELLS).storage()?;
        tx.open_table(CURSOR)
            .storage()?
            .insert(0, encoded(&(initial.clone(), 0u64))?.as_slice())
            .storage()?;
        tx.commit().storage()?;
        File::open(root)?.sync_all()?;
        Ok(Self {
            db,
            cursor: initial,
            rows: 0,
        })
    }

    pub fn open(root: &Path) -> Result<Self> {
        let db = builder(CACHE)?.open(root.join("overlay")).storage()?;
        let read = db.begin_read().storage()?;
        let meta = read.open_table(CURSOR).storage()?;
        let (cursor, rows) = decode(meta.get(0).storage()?.ok_or(BAD)?.value())?;
        ensure(
            read.open_table(CELLS).storage()?.len().storage()? == rows,
            BAD,
        )?;
        Ok(Self { db, cursor, rows })
    }

    // The visible row index and the selected applied position move together.
    pub fn fold(&mut self, queue: &Path, expected: &Tip, cancel: bool) -> Result<()> {
        ensure(
            expected.base == self.cursor.base && self.cursor.n.checked_add(1) == Some(expected.n),
            BAD,
        )?;
        let name = part(expected.n);
        let raw = read(queue, &name)?;
        ensure(digest(&raw) == expected.hash, BAD)?;
        let batch: Batch = decode(&raw)?;
        ensure(batch.prior == self.cursor && !batch.rows.is_empty(), BAD)?;
        let tx = begin_write(&self.db, RecoveryMode::Scan)?;
        let count = {
            let mut table = tx.open_table(CELLS).storage()?;
            for row in &batch.rows {
                table
                    .insert(row.key().as_str(), encoded(row)?.as_slice())
                    .storage()?;
            }
            table.len().storage()?
        };
        if cancel {
            tx.abort().storage()?;
            return Err(Error::Invalid("interrupted fold"));
        }
        tx.open_table(CURSOR)
            .storage()?
            .insert(0, encoded(&(expected, count))?.as_slice())
            .storage()?;
        tx.commit().storage()?;
        let check = self
            .db
            .begin_read()
            .storage()?
            .open_table(CELLS)
            .storage()?;
        for row in &batch.rows {
            ensure(
                check.get(row.key().as_str()).storage()?.ok_or(BAD)?.value() == encoded(row)?,
                BAD,
            )?;
        }
        self.cursor = expected.clone();
        self.rows = count;
        fs::remove_file(queue.join(name))?;
        Ok(())
    }

    pub fn recover(root: &Path, base: &str, retained: &Tip) -> Result<(Self, u64)> {
        let latest: Tip = decode(&read(&root.join("witness"), "latest")?)?;
        ensure(latest == *retained && latest.base == base, BAD)?;
        let mut index = Self::open(root)?;
        let debt = latest.n.checked_sub(index.cursor.n).ok_or(BAD)?;
        ensure(debt <= LIMIT, BAD)?;
        let queue = root.join("queue");
        let mut chain = vec![];
        let mut tip = latest;
        while tip.n > index.cursor.n {
            let raw = read(&queue, &part(tip.n))?;
            ensure(digest(&raw) == tip.hash, BAD)?;
            let batch: Batch = decode(&raw)?;
            ensure(batch.prior.n.checked_add(1) == Some(tip.n), BAD)?;
            chain.push(tip);
            tip = batch.prior;
        }
        ensure(tip == index.cursor, BAD)?;
        if tip.n == 0 {
            ensure(tip.hash == base, BAD)?;
        }
        for next in chain.iter().rev() {
            index.fold(&queue, next, false)?;
        }
        ensure(index.cursor == *retained, BAD)?;
        Ok((index, debt))
    }

    // Private restore, never an independently serving or open second Store.
    pub fn materialize(&self, stage: &Path) -> Result<u64> {
        let db = builder(CACHE)?.open(stage.join(STORE_FILE)).storage()?;
        let input = self
            .db
            .begin_read()
            .storage()?
            .open_table(CELLS)
            .storage()?;
        let mut rows = input.iter().storage()?.peekable();
        let mut written = 0;
        while rows.peek().is_some() {
            let tx = begin_write(&db, RecoveryMode::Scan)?;
            for pair in rows.by_ref().take(64) {
                let (k, v) = pair.storage()?;
                let row: Row = decode(v.value())?;
                ensure(row.key() == k.value(), BAD)?;
                row.install(&tx)?;
                written += 1;
            }
            tx.commit().storage()?;
        }
        ensure(written == self.rows, BAD)?;
        crate::inspect(&db)?;
        Ok(written)
    }
}
