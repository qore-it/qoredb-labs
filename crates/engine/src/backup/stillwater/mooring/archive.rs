use super::{
    BAD, CACHE, LIMIT, Reply, digest, ensure, issue,
    rows::{self, Row},
};
mod group;
use crate::{
    Cut, Error, RecoveryMode, Result, STORE_FILE, Store, begin_write, builder, error::StorageResult,
};
use redb::{Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const CELLS: TableDefinition<&str, &[u8]> = TableDefinition::new("mooring.images");
const CURSOR: TableDefinition<u8, &[u8]> = TableDefinition::new("mooring.applied");
pub(super) const MAX: usize = 256 << 10;

#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Phases {
    pub source_start: Option<Instant>,
    pub ordinary: Duration,
    pub capture: Duration,
    pub publish: Duration,
    pub selection: Duration,
    pub file: Duration,
    pub directory: Duration,
    pub check: Duration,
    pub file_calls: u64,
    pub dir_calls: u64,
}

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

#[derive(Clone)]
pub(super) struct Image {
    pub tip: Tip,
    pub body: Vec<u8>,
}

// Private preparation is not permission to expose a reply.
pub(super) fn prepare(
    db: &mut Store,
    old: Cut,
    last: u64,
    prior: &Tip,
    replies: &[Reply],
) -> Result<(Image, Reply, Phases)> {
    let n = prior.n.checked_add(1).ok_or(BAD)?;
    let source_start = Instant::now();
    let reply = issue(db, old, n, last, replies)?;
    let ordinary = source_start.elapsed();
    let start = Instant::now();
    let rows = rows::capture(db, &reply)?;
    let image = image(prior, rows)?;
    let phases = Phases {
        source_start: Some(source_start),
        ordinary,
        capture: start.elapsed(),
        ..Default::default()
    };
    Ok((image, reply, phases))
}

fn image(prior: &Tip, rows: Vec<Row>) -> Result<Image> {
    let body = encoded(&Batch {
        prior: prior.clone(),
        rows,
    })?;
    let tip = Tip {
        base: prior.base.clone(),
        n: prior.n.checked_add(1).ok_or(BAD)?,
        hash: digest(&body),
    };
    Ok(Image { tip, body })
}

// This snapshot has the final metadata of the group. Its images may be
// folded privately one by one but must be selected and restored together.
pub(super) fn capture_group(
    db: &Store,
    prior: &Tip,
    base: Cut,
    replies: &[Reply],
) -> Result<Vec<Image>> {
    let snap = super::Snapshot::pin(db)?;
    let mut through = base.sequence;
    let mut images: Vec<Image> = Vec::with_capacity(replies.len());
    for reply in replies {
        let Reply::Decision(cut, request, out) = reply else {
            return Err(BAD);
        };
        ensure(
            *cut == base
                && base.store_id == snap.info.store_id
                && out.store_id == base.store_id
                && out.base == Some(base.sequence)
                && out.checked_through == through
                && out.request_id == request.request_id,
            BAD,
        )?;
        if out.sequence.is_some() {
            through = through.checked_add(1).ok_or(BAD)?;
        }
        let rows = rows::capture_at(&snap, reply, through)?;
        let last = images.last().map_or(prior, |i| &i.tip);
        images.push(image(last, rows)?);
    }
    ensure(through == snap.info.head, BAD)?;
    Ok(images)
}

fn encoded(value: &impl Serialize) -> Result<Vec<u8>> {
    let data = serde_json::to_vec(value).storage()?;
    ensure(data.len() <= MAX, Error::Limit("postimage bytes"))?;
    Ok(data)
}

fn decode<T: DeserializeOwned>(data: &[u8]) -> Result<T> {
    serde_json::from_slice(data).map_err(|_| BAD)
}

pub(super) fn publish(dir: &Path, name: &str, bytes: &[u8], bill: &mut Phases) -> Result<()> {
    let staged = dir.join("unpublished");
    let mut out = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&staged)?;
    out.write_all(bytes)?;
    let start = Instant::now();
    out.sync_all()?;
    bill.file += start.elapsed();
    bill.file_calls += 1;
    fs::rename(staged, dir.join(name))?;
    let parent = File::open(dir)?;
    let start = Instant::now();
    parent.sync_all()?;
    bill.directory += start.elapsed();
    bill.dir_calls += 1;
    let start = Instant::now();
    ensure(read(dir, name)? == bytes, BAD)?;
    bill.check += start.elapsed();
    Ok(())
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
        let gate = Self::empty(root, base)?;
        publish(
            &gate.witness,
            "latest",
            &encoded(&gate.tip)?,
            &mut Phases::default(),
        )?;
        Ok(gate)
    }

    pub fn empty(root: &Path, base: &str) -> Result<Self> {
        let gate = Self::detached(root, base);
        fs::create_dir(&gate.queue)?;
        fs::create_dir(&gate.witness)?;
        File::open(root)?.sync_all()?;
        Ok(gate)
    }

    pub fn detached(root: &Path, base: &str) -> Self {
        let tip = Tip {
            base: base.to_owned(),
            n: 0,
            hash: base.to_owned(),
        };
        Self {
            tip,
            queue: root.join("queue"),
            witness: root.join("witness"),
            bytes: 0,
            peak_bytes: 0,
            witness_bytes: 0,
            replies: vec![],
            blocked: false,
        }
    }

    pub fn submit(&mut self, db: &mut Store, old: Cut, last: u64, applied: u64) -> Result<Tip> {
        self.measured(db, old, last, applied, Self::files)
            .map(|(tip, _)| tip)
    }

    pub fn files(
        &self,
        tip: &Tip,
        payload: &[u8],
        marker: &[u8],
        times: &mut Phases,
    ) -> Result<()> {
        publish(&self.queue, &part(tip.n), payload, times)?;
        publish(&self.witness, "latest", marker, times)
    }

    pub fn measured(
        &mut self,
        db: &mut Store,
        old: Cut,
        last: u64,
        applied: u64,
        persist: impl FnOnce(&Gate, &Tip, &[u8], &[u8], &mut Phases) -> Result<()>,
    ) -> Result<(Tip, Phases)> {
        ensure(!self.blocked, Error::NeedsRecovery)?;
        let debt = self.tip.n.checked_sub(applied).ok_or(BAD)?;
        ensure(debt < LIMIT, Error::Limit("archive backpressure"))?;
        self.blocked = true;
        let (Image { tip, body: payload }, reply, mut phases) =
            prepare(db, old, last, &self.tip, &self.replies)?;
        let start = Instant::now();
        let marker = encoded(&tip)?;
        phases.capture += start.elapsed();
        let start = Instant::now();
        persist(self, &tip, &payload, &marker, &mut phases)?;
        phases.publish = start.elapsed();
        self.bytes += payload.len() as u64;
        self.peak_bytes = self.peak_bytes.max(payload.len());
        self.witness_bytes += marker.len() as u64;
        self.replies.push(reply);
        self.blocked = false;
        self.tip = tip.clone();
        Ok((tip, phases))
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
        // A rotated suffix must still identify its sealed predecessor
        // after its cursor and the last slots at that boundary advance.
        if initial.n != 0 {
            tx.open_table(CURSOR)
                .storage()?
                .insert(1, encoded(&initial)?.as_slice())
                .storage()?;
        }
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

    pub fn check_origin(&self, expected: &Tip) -> Result<()> {
        let read = self.db.begin_read().storage()?;
        let meta = read.open_table(CURSOR).storage()?;
        let origin: Tip = decode(meta.get(1).storage()?.ok_or(BAD)?.value())?;
        ensure(origin == *expected && self.cursor.n >= origin.n, BAD)
    }

    // The visible row index and the selected applied position move together.
    pub fn fold(&mut self, queue: &Path, expected: &Tip, cancel: bool) -> Result<()> {
        let name = part(expected.n);
        let raw = read(queue, &name)?;
        self.apply_image(&raw, expected, cancel)?;
        fs::remove_file(queue.join(name))?;
        Ok(())
    }

    pub fn prior(raw: &[u8], expected: &Tip) -> Result<Tip> {
        ensure(digest(raw) == expected.hash, BAD)?;
        let batch: Batch = decode(raw)?;
        ensure(
            batch.prior.base == expected.base && batch.prior.n.checked_add(1) == Some(expected.n),
            BAD,
        )?;
        Ok(batch.prior)
    }

    pub fn apply_image(&mut self, raw: &[u8], expected: &Tip, cancel: bool) -> Result<()> {
        ensure(
            expected.base == self.cursor.base && self.cursor.n.checked_add(1) == Some(expected.n),
            BAD,
        )?;
        ensure(digest(raw) == expected.hash, BAD)?;
        let batch: Batch = decode(raw)?;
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
            let prior = Self::prior(&raw, &tip)?;
            chain.push(tip);
            tip = prior;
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
