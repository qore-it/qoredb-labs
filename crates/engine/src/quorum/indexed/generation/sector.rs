//! Experimental fixed-width sectors for a selected, closed D050 history.
use super::{
    format::{Cursor, Streams},
    *,
};
use crate::handoff::branches::Document;
use hmac::{Hmac, KeyInit, Mac};

mod live;
mod projection;
mod read;
pub mod volume;
pub use live::{Access, Alignment, Reader};
pub use projection::{Answer, Lookup, Request};
pub use read::{Audit, Round};
#[cfg(test)]
mod tests;

const N: usize = 512;
const HEAD: usize = 73;
const INDEX: usize = HEAD + 32;
const MAX_KEYS_PER_ROUTE: usize = 64;
type Sector = [u8; N];

pub struct Files {
    pub root: Vec<u8>,
    pub packs: Vec<Vec<u8>>,
    pub routes: Vec<u8>,
}

pub struct Choice<'a> {
    pub domain: StoreId,
    pub epoch: u64,
    pub k: usize,
    pub positions: usize,
    pub root_sha256: &'a str,
}

// Reproducible fixture key, not a production authentication secret.
fn auth(head: &[u8], label: &[u8], bytes: &[u8]) -> Result<Hmac<Sha256>> {
    let mut hash = Sha256::new();
    hash.update(b"qoredb/sector-test/v1");
    hash.update(&head[16..32]);
    let mut mac = Hmac::<Sha256>::new_from_slice(&hash.finalize()).map_err(|_| Failure::Invalid)?;
    mac.update(head);
    mac.update(label);
    mac.update(bytes);
    Ok(mac)
}

fn tagged(head: &[u8], label: &[u8], value: &[u8]) -> Result<Sector> {
    require(value.len() <= 480)?;
    let mut b = [0; N];
    b[..value.len()].copy_from_slice(value);
    let tag = auth(head, label, &b[..480])?.finalize().into_bytes();
    b[480..].copy_from_slice(&tag);
    Ok(b)
}

fn verify(head: &[u8], label: &[u8], b: &Sector) -> Result<()> {
    auth(head, label, &b[..480])?
        .verify_slice(&b[480..])
        .map_err(|_| Failure::Corrupt)
}

fn label(slot: usize, ordinal: usize) -> [u8; 4] {
    let [a, b] = (slot as u16).to_le_bytes();
    [b'v', a, b, ordinal as u8]
}

fn geometry(k: usize, epoch: u64, n: usize) -> Result<()> {
    require(
        matches!(k, 2 | 3) && epoch != 0 && (WIDTH..=1536).contains(&n) && n.is_multiple_of(WIDTH),
    )
}

/// Encode the already selected canonical decisions, not uncommitted intents.
pub fn pack(domain: StoreId, k: usize, epoch: u64, source: &[u8]) -> Result<Files> {
    if source.len() > 8 << 20 {
        return Err(Failure::Limit);
    }
    let rows: Vec<Row> = serde_json::from_slice(source).map_err(|_| Failure::Invalid)?;
    geometry(k, epoch, rows.len())?;
    require(canonical(&rows)? == source)?;
    encode_rows(domain, k, epoch, &rows, 0, &mut Prev::new(), b"QDBSEC01")
}

fn encode_rows(
    domain: StoreId,
    k: usize,
    epoch: u64,
    rows: &[Row],
    first: usize,
    previous: &mut Prev,
    magic: &[u8; 8],
) -> Result<Files> {
    let source = canonical(&rows)?;
    let mut meta = vec![];
    let mut ids = BTreeSet::new();
    let mut counts = vec![0; rows.len() / 2];
    let mut writes = 0usize;
    for (i, (t, d)) in rows.iter().enumerate() {
        let cut = &t.base.cut;
        let start = i / WIDTH * WIDTH;
        t.check()?;
        let committed = d.verdict == Verdict::Committed;
        require(
            t.actor == 0
                && t.base.branch == 0
                && t.base.policy == 0
                && cut.domain == domain
                && cut.through <= (first + start) as u64
                && cut.group == cut.through
                && cut.epoch == 1
                && cut.checkpoint == cut.through + 2
                && ids.insert(t.id)
                && t.writes.len() <= 4
                && (!committed || !t.writes.is_empty())
                && (d.verdict != Verdict::ReadOnly || t.writes.is_empty())
                && d.receipt
                    == Receipt {
                        store_id: domain,
                        sequence: (first + i) as u64 + 1,
                        events: if committed { t.writes.len() as u16 } else { 0 },
                    },
        )?;
        if i == start {
            Streams::base(&mut meta, cut)?;
        } else {
            require(cut == &rows[start].0.base.cut)?;
        }
        meta.extend(t.id.to_le_bytes());
        Streams::controls(&mut meta, t, *d)?;
        counts[i / 2] |= (t.writes.len() as u8 | (u8::from(committed) << 3)) << (4 * (i % 2));
        writes += t.writes.len();
    }
    let mut root = magic.to_vec();
    root.extend(epoch.to_le_bytes());
    root.extend(domain.0);
    root.push(k as u8);
    root.extend((rows.len() as u16).to_le_bytes());
    root.extend((writes as u16).to_le_bytes());
    root.extend((meta.len() as u32).to_le_bytes());
    root.extend(sum(&source));
    let mut body = Vec::with_capacity(writes * N + meta.len());
    let mut keys = BTreeMap::<u8, Vec<u8>>::new();
    for (i, (t, d)) in rows.iter().enumerate() {
        for (j, w) in t.writes.iter().enumerate() {
            let Edit::Put(text) = &w.edit else {
                return Err(Failure::Invalid);
            };
            require(text.len() == SIZE)?;
            let time = i32::try_from(w.time).map_err(|_| Failure::Limit)?;
            let mut val = text.as_bytes().to_vec();
            val.push(w.key);
            val.extend(time.to_le_bytes());
            let prev = if d.verdict == Verdict::Committed {
                let list = keys.entry(w.key).or_insert_with(|| vec![0]);
                require((list[0] as usize) < MAX_KEYS_PER_ROUTE)?;
                list[0] += 1;
                list.extend(((first + i + 1) as u16).to_le_bytes());
                list.push(j as u8);
                list.extend(time.to_le_bytes());
                previous.insert(
                    w.key,
                    VersionId {
                        transaction: (first + i) as u64 + 1,
                        ordinal: j as u16,
                    },
                )
            } else {
                None
            };
            val.extend(prev.map_or(0, |v| v.transaction as u16).to_le_bytes());
            val.push(prev.map_or(0, |v| v.ordinal as u8));
            body.extend(tagged(&root, &label(first + i + 1, j), &val)?);
        }
    }
    require(!keys.is_empty())?;
    body.extend(meta);
    let packs = protect(&body, k);
    let mut bitmap = [0u8; 32];
    let mut routes = vec![];
    for (key, list) in keys {
        bitmap[key as usize / 8] |= 1 << (key % 8);
        routes.extend(tagged(&root, &[b'r', key], &list)?);
    }
    routes.resize(routes.len().next_multiple_of(PAGE), 0);
    root.extend(bitmap);
    root.extend(counts);
    for p in &packs {
        root.extend(sum(p));
    }
    root.extend(sum(&routes));
    Ok(Files {
        root,
        packs,
        routes,
    })
}

fn decode(slot: usize, ordinal: usize, b: &Sector) -> Result<Document> {
    let mut c = Cursor(&b[SIZE..480]);
    let [key] = c.take()?;
    let time = i32::from_le_bytes(c.take()?) as i64;
    let transaction = u16::from_le_bytes(c.take()?) as u64;
    let [j] = c.take()?;
    require(transaction < slot as u64 && j < 4 && (transaction != 0 || j == 0))?;
    Ok(Document {
        key,
        time,
        id: VersionId {
            transaction: slot as u64,
            ordinal: ordinal as u16,
        },
        previous: (transaction != 0).then_some(VersionId {
            transaction,
            ordinal: j as u16,
        }),
        edit: Edit::Put(
            std::str::from_utf8(&b[..SIZE])
                .map_err(|_| Failure::Corrupt)?
                .into(),
        ),
    })
}

fn unpack(head: &[u8], domain: StoreId, raw: &[u8], first: usize) -> Result<Vec<u8>> {
    let positions = u16::from_le_bytes([head[33], head[34]]) as usize;
    let writes = u16::from_le_bytes([head[35], head[36]]) as usize;
    let len = u32::from_le_bytes(head[37..41].try_into().expect("header")) as usize;
    let (values, rest) = raw.split_at_checked(writes * N).ok_or(Failure::Corrupt)?;
    let (meta, pad) = rest.split_at_checked(len).ok_or(Failure::Corrupt)?;
    require(pad.iter().all(|&b| b == 0))?;
    let mut c = Cursor(meta);
    let mut slots = values.as_chunks::<N>().0.iter();
    let mut streams = Streams::default();
    for group in 0..positions / WIDTH {
        let base = c.take::<40>()?;
        for i in 0..WIDTH {
            let pos = first + group * WIDTH + i + 1;
            streams.meta.extend(c.take::<8>()?);
            streams.meta.extend(base);
            let before = c.0;
            let [_, nr, ns, nu, nw] = c.take()?;
            for _ in 0..nr {
                c.observation()?;
            }
            c.0 =
                c.0.get(2 * ns as usize + nu as usize..)
                    .ok_or(Failure::Corrupt)?;
            streams.meta.extend(&before[..before.len() - c.0.len()]);
            for j in 0..nw as usize {
                let sector = slots.next().ok_or(Failure::Corrupt)?;
                verify(head, &label(pos, j), sector)?;
                let d = decode(pos, j, sector)?;
                streams.values.extend(&sector[..SIZE]);
                streams.meta.push(d.key);
                streams.meta.extend(d.time.to_le_bytes());
                streams
                    .meta
                    .extend(d.previous.map_or(0, |v| v.transaction).to_le_bytes());
                streams
                    .meta
                    .extend(d.previous.map_or(0, |v| v.ordinal).to_le_bytes());
            }
        }
    }
    require(c.0.is_empty() && slots.len() == 0)?;
    let meta = streams.meta.len();
    let joined = streams.join(Layout::Dense);
    let seal = Seal {
        domain,
        layout: Layout::Dense,
        epoch: u64::from_le_bytes(head[8..16].try_into().expect("header")),
        k: head[32] as usize,
        first,
        positions,
        writes,
        meta,
        bytes: joined.len(),
        rows: head[41..HEAD].try_into().expect("header"),
        digest: [0; 32],
    };
    Ok(format::restore(&seal, &joined)?.0)
}
