//! Fixed-width fixture only. The bucket is a checked complete set, not
//! a filter. Both lineages for one entity must hash to the same bucket.
use super::{
    fixture::{self, Decision},
    geometry::{Layout, SLOTS, WIDTH},
    history::{FORK, History},
    sector::Page,
};
use qoredb::{
    BranchOrder, BranchVersion, Conflict, Operation, Selector, StoreId, TransactionOutcome,
    TransactionStatus, Version, VersionId,
};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, String>;
pub type Receipt = [u8; 128];
const ENTRY: usize = 80;

pub struct Source {
    pub points: Vec<[Page; WIDTH]>,
    pub receipts: Vec<Page>,
    pub seeds: [u32; 2],
    pub last: Receipt,
}

pub fn bucket(key: &str, seed: u32, modulus: usize) -> usize {
    let mut h = Sha256::new();
    h.update(seed.to_be_bytes());
    h.update(key.as_bytes());
    let hash = h.finalize();
    (u64::from_le_bytes(hash[..8].try_into().unwrap()) % modulus as u64) as usize
}

fn choose(keys: &[&str], buckets: usize, width: usize) -> Result<u32> {
    (0..4096)
        .find(|&seed| {
            let mut counts = vec![0; buckets];
            keys.iter().all(|key| {
                let id = bucket(key, seed, buckets);
                counts[id] += 1;
                counts[id] <= width
            })
        })
        .ok_or_else(|| "no pilot covers every record".into())
}

fn id_bytes(out: &mut [u8], id: Option<VersionId>) {
    if let Some(v) = id {
        assert_ne!(v.transaction, 0);
        out[..8].copy_from_slice(&v.transaction.to_le_bytes());
        out[8..10].copy_from_slice(&v.ordinal.to_le_bytes());
    }
}
fn id(raw: &[u8]) -> Option<VersionId> {
    let transaction = u64::from_le_bytes(raw[..8].try_into().unwrap());
    (transaction != 0).then(|| VersionId {
        transaction,
        ordinal: u16::from_le_bytes(raw[8..10].try_into().unwrap()),
    })
}

fn insert(page: &mut [Page; WIDTH], row: &BranchVersion) -> Result<()> {
    let v = &row.version;
    let (tag, bytes) = match &v.operation {
        Operation::Put { payload } => (1, payload.as_bytes()),
        Operation::Restore { payload } => (2, payload.as_bytes()),
        Operation::Delete { reason } => (3, reason.as_bytes()),
    };
    if v.entity.len() != 7 || bytes.len() > 1024 {
        return Err("record outside fixed profile".into());
    }
    let (slot, entry) = page[0]
        .as_chunks_mut::<ENTRY>()
        .0
        .iter_mut()
        .enumerate()
        .find(|(_, e)| e[0] == 0)
        .ok_or("whole-chain overflow")?;
    entry[0] = tag + 4 * u8::from(row.origin == "side");
    entry[1..8].copy_from_slice(v.entity.as_bytes());
    id_bytes(&mut entry[8..18], Some(v.id));
    entry[18..26].copy_from_slice(&v.event_time.ok_or("untimed input")?.to_le_bytes());
    id_bytes(&mut entry[26..36], v.predecessor);
    id_bytes(&mut entry[36..46], v.prior_live);
    entry[46..48].copy_from_slice(&(bytes.len() as u16).to_le_bytes());
    entry[48..].copy_from_slice(&Sha256::digest(bytes));
    for (i, chunk) in bytes.chunks(512).enumerate() {
        page[1 + slot * 2 + i][..chunk.len()].copy_from_slice(chunk);
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub struct Query<'a> {
    pub side: bool,
    pub pin: u64,
    pub key: &'a str,
    pub selector: Selector,
}

pub struct Target {
    pub slot: usize,
    side: bool,
    id: VersionId,
    time: i64,
    entry: [u8; ENTRY],
}

pub fn select(page: &Page, q: Query<'_>) -> Result<Option<Target>> {
    let mut best: Option<((i64, u64), Target)> = None;
    for (slot, e) in page.as_chunks::<ENTRY>().0.iter().enumerate() {
        if e[0] == 0 || &e[1..8] != q.key.as_bytes() {
            continue;
        }
        let side = e[0] & 4 != 0;
        let id = id(&e[8..18]).ok_or("missing id")?;
        let seq = id.transaction;
        if seq > q.pin || side != (q.side && seq > FORK) {
            continue;
        }
        let time = i64::from_le_bytes(e[18..26].try_into().unwrap());
        let rank = match q.selector {
            Selector::Latest => (0, seq),
            Selector::Oldest => (0, u64::MAX - seq),
            Selector::Exact(wanted) if wanted == id => (0, seq),
            Selector::EventTime(t) if time <= t => (time, seq),
            _ => continue,
        };
        if best.as_ref().is_some_and(|b| b.0 == rank) {
            return Err("ambiguous winner".into());
        }
        if best.as_ref().is_none_or(|b| b.0 < rank) {
            best = Some((
                rank,
                Target {
                    slot,
                    side,
                    id,
                    time,
                    entry: *e,
                },
            ));
        }
    }
    Ok(best.map(|b| b.1))
}

impl Target {
    pub fn hydrate(self, ids: [StoreId; 2], pages: [Page; 2]) -> Result<BranchVersion> {
        let e = self.entry;
        let n = u16::from_le_bytes(e[46..48].try_into().unwrap()) as usize;
        let raw = pages.as_flattened();
        if n > raw.len()
            || raw[n..].iter().any(|&b| b != 0)
            || Sha256::digest(&raw[..n])[..] != e[48..]
        {
            return Err("body mismatch".into());
        }
        let text = std::str::from_utf8(&raw[..n])
            .map_err(|e| e.to_string())?
            .to_owned();
        let operation = match e[0] & 3 {
            1 => Operation::Put { payload: text },
            2 => Operation::Restore { payload: text },
            3 => Operation::Delete { reason: text },
            _ => return Err("bad tag".into()),
        };
        let label = |i: VersionId| {
            if self.side && i.transaction > FORK {
                "side".into()
            } else {
                "main".into()
            }
        };
        let predecessor = id(&e[26..36]);
        let prior_live = id(&e[36..46]);
        Ok(BranchVersion {
            origin: label(self.id),
            origin_id: ids[usize::from(self.side)],
            predecessor_origin: predecessor.map(label),
            prior_live_origin: prior_live.map(label),
            version: Version {
                id: self.id,
                entity: String::from_utf8(e[1..8].to_vec()).map_err(|e| e.to_string())?,
                predecessor,
                prior_live,
                event_time: Some(self.time),
                operation,
            },
        })
    }
}

fn receipt(row: &Decision, position: usize) -> Receipt {
    let mut b = [0; 128];
    let o = &row.outcome;
    b[0] = 1 + u8::from(row.order.is_some());
    b[1..8].copy_from_slice(o.request_id.as_bytes());
    b[8..72].copy_from_slice(row.intent.as_bytes());
    let order = row.order.unwrap_or(BranchOrder { main: 0, serial: 0 });
    for (i, x) in [
        o.base.unwrap(),
        o.checked_through,
        o.sequence.unwrap_or(0),
        order.main,
        order.serial,
    ]
    .into_iter()
    .enumerate()
    {
        b[72 + i * 8..80 + i * 8].copy_from_slice(&x.to_le_bytes());
    }
    b[112..114].copy_from_slice(&o.events.to_le_bytes());
    let (code, index) = match o.conflict {
        Some(Conflict::Condition { index }) => (1, index),
        Some(Conflict::Write { index }) => (2, index),
        None => (0, 0),
    };
    b[114] = code;
    b[115..119].copy_from_slice(&u32::try_from(index).unwrap().to_le_bytes());
    b[119..127].copy_from_slice(&(position as u64).to_le_bytes());
    b
}

pub fn decision(
    b: &Receipt,
    side: bool,
    key: &str,
    store_id: StoreId,
    recent: bool,
) -> Result<Option<(u64, Decision)>> {
    if b[0] != 1 + u8::from(side) || &b[1..8] != key.as_bytes() {
        return Ok(None);
    }
    let word = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
    if !(if recent { 52..=52 } else { 1..=51 }).contains(&word(119)) {
        return Err("wrong receipt interval".into());
    }
    let index = u32::from_le_bytes(b[115..119].try_into().unwrap()) as usize;
    let conflict = match b[114] {
        0 => None,
        1 => Some(Conflict::Condition { index }),
        2 => Some(Conflict::Write { index }),
        _ => return Err("unknown conflict".into()),
    };
    let sequence = (word(88) != 0).then(|| word(88));
    let status = if conflict.is_some() {
        TransactionStatus::Conflict
    } else if sequence.is_some() {
        TransactionStatus::Committed
    } else {
        TransactionStatus::ReadOnly
    };
    Ok(Some((
        word(119),
        Decision {
            outcome: TransactionOutcome {
                store_id,
                request_id: key.into(),
                base: Some(word(72)),
                checked_through: word(80),
                sequence,
                events: u16::from_le_bytes(b[112..114].try_into().unwrap()),
                conflict,
                status,
            },
            order: side.then(|| BranchOrder {
                main: word(96),
                serial: word(104),
            }),
            intent: std::str::from_utf8(&b[8..72])
                .map_err(|e| e.to_string())?
                .into(),
        },
    )))
}

pub fn build(h: &History, layout: Layout) -> Result<Source> {
    let versions: Vec<_> = h
        .main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|tx| &tx.events)
        .collect();
    let mut decisions = vec![];
    for (i, parts) in fixture::submissions(h).into_iter().enumerate() {
        for (group, (n, rows)) in parts {
            if group % 128 < 64 {
                continue;
            }
            assert_eq!(n as usize, i + 1);
            for (k, v) in rows {
                let record: Decision = serde_json::from_str(&v).unwrap();
                assert_eq!(record.outcome.request_id, k);
                decisions.push((k, receipt(&record, i + 1)));
            }
        }
    }
    assert_eq!((versions.len(), decisions.len()), (133, 52));
    let (id, last) = decisions.pop().unwrap();
    assert_eq!(id, "rq/0036");
    let mut points = vec![[[0; 512]; WIDTH]; layout.buckets(false)];
    let mut receipts = vec![[0; 512]; layout.buckets(true)];
    let p = choose(
        &versions
            .iter()
            .map(|v| v.version.entity.as_str())
            .collect::<Vec<_>>(),
        points.len(),
        SLOTS,
    )?;
    let r = choose(
        &decisions.iter().map(|v| v.0.as_str()).collect::<Vec<_>>(),
        receipts.len(),
        4,
    )?;
    for v in versions {
        let i = bucket(&v.version.entity, p, points.len());
        insert(&mut points[i], v)?;
    }
    for (key, raw) in decisions {
        let i = bucket(&key, r, receipts.len());
        let slot = receipts[i]
            .as_chunks_mut::<128>()
            .0
            .iter_mut()
            .find(|b| b[0] == 0)
            .ok_or("receipt overflow")?;
        *slot = raw;
    }
    Ok(Source {
        points,
        receipts,
        seeds: [p, r],
        last,
    })
}

#[test]
fn arbitrary_depth_is_not_a_whole_chain_slot() {
    let keys = ["r0/0001"; SLOTS + 1];
    assert!(choose(&keys[..SLOTS], 97, SLOTS).is_ok());
    assert!(choose(&keys, 97, SLOTS).is_err());
}

#[test]
fn late_ties_choose_recorded_order_and_verify_both_halves() {
    let mut page = [[0; 512]; WIDTH];
    let store = StoreId([1; 16]);
    let key = "r0/0001";
    for (seq, time) in [(1, 90), (2, 40), (3, 40)] {
        let v = BranchVersion {
            origin: "main".into(),
            origin_id: store,
            predecessor_origin: None,
            prior_live_origin: None,
            version: Version {
                entity: key.into(),
                id: VersionId {
                    transaction: seq,
                    ordinal: 0,
                },
                event_time: Some(time),
                predecessor: None,
                prior_live: None,
                operation: Operation::Put {
                    payload: format!("{seq}").repeat(1000),
                },
            },
        };
        insert(&mut page, &v).unwrap();
    }
    for (pin, time, tx) in [(2, 40, 2), (3, 40, 3), (3, 90, 1)] {
        let pick = || {
            select(
                &page[0],
                Query {
                    side: false,
                    pin,
                    key,
                    selector: Selector::EventTime(time),
                },
            )
            .unwrap()
            .unwrap()
        };
        let v = pick();
        assert_eq!(v.id.transaction, tx);
        let lo = 2 * v.slot + 1;
        let halves = [page[lo], page[lo + 1]];
        let answer = v.hydrate([store; 2], halves).unwrap();
        assert_eq!(
            answer.version.operation.payload().unwrap(),
            format!("{tx}").repeat(1000)
        );
        for part in 0..2 {
            let mut changed = halves;
            changed[part][2] ^= 1;
            assert!(pick().hydrate([store; 2], changed).is_err());
        }
    }
}
