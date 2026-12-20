//! Read the closed generated stores without opening the QoreDB engine.
use super::*;
use redb::{ReadableDatabase, ReadableTableMetadata, TableDefinition};
use rustix::fs::{CWD, Mode, OFlags, openat};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    os::unix::{fs::MetadataExt, io::AsRawFd},
};

const METADATA: TableDefinition<u8, &[u8]> = TableDefinition::new("qoredb.metadata");
const FRAMES: TableDefinition<u64, &[u8]> = TableDefinition::new("qoredb.frames");
const FLAGS: OFlags = OFlags::RDONLY
    .union(OFlags::CLOEXEC)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::NONBLOCK);
const MAX_FILE: u64 = 16 << 20;
const MAX_TX: usize = 1 << 20;

fn err(e: impl std::fmt::Display) -> GoalError {
    bad(&format!("physical store: {e}"))
}

pub(super) struct Dir(File);
impl Dir {
    pub fn open(root: &Path) -> Result<Self> {
        let fd = openat(CWD, root, FLAGS | OFlags::DIRECTORY, Mode::empty()).map_err(err)?;
        Ok(Self(fd.into()))
    }

    pub fn sub(&self, path: &str) -> Result<Self> {
        let mut fd = self.0.try_clone()?;
        for name in path.split('/') {
            require(!matches!(name, "" | "." | ".."), "invalid store component")?;
            fd = openat(&fd, name, FLAGS | OFlags::DIRECTORY, Mode::empty())
                .map_err(err)?
                .into();
        }
        Ok(Self(fd))
    }

    fn file(&self, name: &str, limit: u64) -> Result<File> {
        let f: File = openat(&self.0, name, FLAGS, Mode::empty())
            .map_err(err)?
            .into();
        let m = f.metadata()?;
        require(
            m.is_file() && m.nlink() == 1 && (1..=limit).contains(&m.len()),
            "invalid physical evidence file",
        )?;
        Ok(f)
    }

    pub fn manifest(&self) -> Result<Value> {
        let mut bytes = vec![];
        self.file("manifest.json", 8192)?
            .take(8193)
            .read_to_end(&mut bytes)?;
        require(bytes.len() <= 8192, "oversized seed manifest")?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Id {
    transaction: u64,
    ordinal: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Operation {
    kind: String,
    payload: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Event {
    id: Id,
    entity: String,
    event_time: Option<i64>,
    predecessor: Option<Id>,
    prior_live: Option<Id>,
    operation: Operation,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Transaction {
    store_id: [u8; 16],
    sequence: u64,
    request_id: String,
    events: Vec<Event>,
}

pub(super) struct Frame {
    pub len: u64,
    pub digest: String,
    tx: Transaction,
}

impl Frame {
    pub fn events(&self) -> impl Iterator<Item = (&str, &str)> {
        self.tx
            .events
            .iter()
            .map(|v| (v.entity.as_str(), v.operation.payload.as_str()))
    }
    pub fn value(&self, key: &str) -> Result<Value> {
        let text = self
            .events()
            .find(|(name, _)| *name == key)
            .ok_or_else(|| bad("missing stored evidence row"))?
            .1;
        Ok(serde_json::from_str(text)?)
    }

    pub fn check_write(&self, seq: u64, mutations: &[Value]) -> Result<()> {
        require(
            self.tx.request_id == format!("write/{seq}") && self.tx.events.len() == mutations.len(),
            "changed stored ledger request",
        )?;
        for (actual, want) in self.tx.events.iter().zip(mutations) {
            let text = want["operation"]["payload"]
                .as_str()
                .ok_or_else(|| bad("missing expected row"))?;
            let equal = serde_json::from_str::<Value>(&actual.operation.payload)?
                == serde_json::from_str::<Value>(text)?;
            require(
                actual.entity == want["entity"] && actual.event_time.is_none() && equal,
                "stored vote, certificate or status differs from independent history",
            )?;
        }
        Ok(())
    }

    pub fn check_q69_write(&self, seq: u64, votes: &[Value], status: &Value) -> Result<()> {
        require(
            self.tx.request_id == format!("write/{seq}") && self.tx.events.len() == votes.len() + 1,
            "changed stored ledger request",
        )?;
        for (i, (actual, want)) in self.tx.events.iter().zip(votes).enumerate() {
            let text = want["operation"]["payload"]
                .as_str()
                .ok_or_else(|| bad("missing expected vote row"))?;
            let entity = want["entity"]
                .as_str()
                .ok_or_else(|| bad("missing expected vote entity"))?;
            require(
                text.starts_with("Q69:")
                    && actual.id.transaction == seq
                    && actual.id.ordinal == i
                    && actual.entity == entity
                    && actual.event_time.is_none()
                    && actual.operation.kind == "put"
                    && actual.operation.payload == text,
                "stored canonical vote payload differs from independent history",
            )?;
        }
        let actual = self
            .tx
            .events
            .last()
            .ok_or_else(|| bad("missing stored status row"))?;
        let text = status["operation"]["payload"]
            .as_str()
            .ok_or_else(|| bad("missing expected status row"))?;
        let entity = status["entity"]
            .as_str()
            .ok_or_else(|| bad("missing expected status entity"))?;
        let equal = serde_json::from_str::<Value>(&actual.operation.payload)?
            == serde_json::from_str::<Value>(text)?;
        require(
            actual.id.transaction == seq
                && actual.id.ordinal == votes.len()
                && actual.entity == entity
                && actual.event_time.is_none()
                && actual.operation.kind == "put"
                && equal,
            "stored vote status differs from independent history",
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn synthetic(
        seq: u64,
        events: impl IntoIterator<Item = (String, Option<i64>, String, String)>,
    ) -> Self {
        let tx = Transaction {
            store_id: [0; 16],
            sequence: seq,
            request_id: format!("write/{seq}"),
            events: events
                .into_iter()
                .enumerate()
                .map(|(i, (entity, event_time, kind, payload))| Event {
                    id: Id {
                        transaction: seq,
                        ordinal: i,
                    },
                    entity,
                    event_time,
                    predecessor: None,
                    prior_live: None,
                    operation: Operation { kind, payload },
                })
                .collect(),
        };
        Frame {
            len: 0,
            digest: String::new(),
            tx,
        }
    }
}

pub(super) struct Store {
    pub id: [u8; 16],
    pub frames: Vec<Frame>,
    pub cost: [u64; 4],
    pub file_bytes: u64,
    pub file_sha256: String,
    pub stored: u64,
}

fn decode(raw: &[u8]) -> Result<Vec<u8>> {
    require(
        (42..=MAX_TX + 41).contains(&raw.len()) && raw.starts_with(b"QTF1"),
        "invalid lifecycle frame",
    )?;
    let (covered, hash) = raw.split_at(raw.len() - 32);
    require(
        Sha256::digest(covered).as_slice() == hash,
        "lifecycle frame checksum mismatch",
    )?;
    let n = u32::from_be_bytes(covered[5..9].try_into().expect("bounded header")) as usize;
    require((1..=MAX_TX).contains(&n), "unbounded lifecycle record")?;
    let body = &covered[9..];
    let plain = match covered[4] {
        0 if body.len() == n => body.to_vec(),
        1 if body.len() < n => {
            let mut out = vec![0; n];
            let len = lz4_flex::block::decompress_into(body, &mut out).map_err(err)?;
            require(len == n, "wrong decoded frame size")?;
            out
        }
        _ => return Err(bad("unexpected lifecycle codec or length")),
    };
    let compressed = if n >= 1024 {
        Some(lz4_flex::block::compress(&plain))
    } else {
        None
    };
    let selected = compressed
        .as_ref()
        .filter(|c| n.saturating_sub(c.len()) >= 256.max(n / 20));
    require(
        match selected {
            Some(encoded) => covered[4] == 1 && encoded == body,
            None => covered[4] == 0,
        },
        "noncanonical lifecycle frame charge",
    )?;
    Ok(plain)
}

pub(super) fn read(dir: &Dir, count: usize) -> Result<Store> {
    let file = dir.file("store.qdb", MAX_FILE)?;
    let before = file.metadata()?;
    let db = redb::Builder::new()
        .set_cache_size(1 << 20)
        .open_read_only(format!("/proc/self/fd/{}", file.as_raw_fd()))
        .map_err(err)?;
    let txn = db.begin_read().map_err(err)?;
    let meta = txn.open_table(METADATA).map_err(err)?;
    let header = meta
        .get(0)
        .map_err(err)?
        .ok_or_else(|| bad("missing store metadata"))?;
    let raw = header.value();
    require(
        raw.len() == 57 && raw.starts_with(b"QOREDB01") && raw[24] == 1,
        "unexpected lifecycle store format",
    )?;
    let id = raw[8..24].try_into().expect("fixed header");
    let [head, events, logical, stored] = std::array::from_fn(|i| {
        let offset = 25 + 8 * i;
        u64::from_be_bytes(raw[offset..offset + 8].try_into().expect("fixed counter"))
    });
    let table = txn.open_table(FRAMES).map_err(err)?;
    require(
        head == count as u64 && table.len().map_err(err)? == head,
        "unexpected physical store head",
    )?;
    let mut frames = Vec::with_capacity(count);
    let mut cost = [head, 0, 0, 0];
    let mut total = 0;
    for seq in 1..=head {
        let row = table
            .get(seq)
            .map_err(err)?
            .ok_or_else(|| bad("missing lifecycle frame"))?;
        let data = row.value();
        let plain = decode(data)?;
        let tx: Transaction = serde_json::from_slice(&plain)?;
        require(
            tx.store_id == id
                && tx.sequence == seq
                && (1..=256).contains(&tx.events.len())
                && serde_json::to_vec(&tx)? == plain,
            "noncanonical transaction or wrong store",
        )?;
        for (i, v) in tx.events.iter().enumerate() {
            require(
                v.id.transaction == seq && v.id.ordinal == i && v.operation.kind == "put",
                "wrong stored event identity or operation",
            )?;
            cost[1] += 1;
            cost[2] += v.operation.payload.len() as u64;
        }
        cost[3] += plain.len() as u64;
        total += data.len() as u64;
        frames.push(Frame {
            len: data.len() as u64,
            digest: sha256_hex(data),
            tx,
        });
    }
    require(
        (cost[1], cost[2], total) == (events, logical, stored),
        "physical store totals disagree",
    )?;
    let mut bytes = Vec::new();
    (&file).take(MAX_FILE + 1).read_to_end(&mut bytes)?;
    let after = file.metadata()?;
    require(
        before.len() == bytes.len() as u64
            && before.len() == after.len()
            && after.nlink() == 1
            && before.modified()? == after.modified()?,
        "changed physical evidence",
    )?;
    Ok(Store {
        id,
        frames,
        cost,
        stored,
        file_bytes: before.len(),
        file_sha256: sha256_hex(&bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wrap(plain: &[u8], codec: u8, body: &[u8]) -> Vec<u8> {
        let mut bytes = b"QTF1".to_vec();
        bytes.push(codec);
        bytes.extend_from_slice(&(plain.len() as u32).to_be_bytes());
        bytes.extend_from_slice(body);
        bytes.extend_from_slice(&Sha256::digest(&bytes));
        bytes
    }
    #[test]
    fn frame_charge_follows_the_record_not_a_rehashed_envelope() {
        let plain = [b'a'; 2048];
        let body = lz4_flex::block::compress(&plain);
        let mut compressed = wrap(&plain, 1, &body);
        assert_eq!(decode(&compressed).unwrap(), plain);
        assert!(decode(&wrap(&plain, 0, &plain)).is_err());
        assert!(decode(&wrap(&plain[..1024], 1, &body)).is_err());
        compressed[10] ^= 1;
        assert!(decode(&compressed).is_err());
        assert_eq!(decode(&wrap(b"abc", 0, b"abc")).unwrap(), b"abc");
        assert!(decode(&wrap(b"abc", 1, b"abc")).is_err());
        assert!(decode(&[0; 41]).is_err());
    }
    #[test]
    fn reject_linked_files_and_aliased_components() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = Dir::open(dir.path()).unwrap();
        let store = dir.path().join("store.qdb");
        fs::write(&store, "not a database").unwrap();
        fs::hard_link(&store, dir.path().join("alias")).unwrap();
        assert!(root.file("store.qdb", 1024).is_err());
        symlink(dir.path(), dir.path().join("seed")).unwrap();
        assert!(root.sub("seed").is_err());
        assert!(root.sub("../ledger").is_err());
    }
}
