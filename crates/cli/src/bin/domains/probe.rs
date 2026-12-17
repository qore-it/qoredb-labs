use super::*;
use qoredb::{Selector, Version, VersionId};
use sha2::{Digest, Sha256};

pub(super) fn point(store: &DomainStore, seq: u64) -> Result<Version> {
    let db = store.reader();
    let entity = format!("record/{}", (seq - 1) % 2);
    let id = VersionId {
        transaction: seq,
        ordinal: 0,
    };
    let value = db
        .point(db.pin(Some(seq))?, &entity, Selector::Exact(id))?
        .ok_or("missing generated point")?;
    if value.id != id || value.entity != entity {
        return Err("incorrect generated version identity".into());
    }
    Ok(value)
}

pub(super) fn add(hash: &mut Sha256, v: Value) -> Result<()> {
    let data = serde_json::to_vec(&v)?;
    hash.update((data.len() as u64).to_be_bytes());
    hash.update(data);
    Ok(())
}

pub(super) fn digest(h: Sha256) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in h.finalize() {
        write!(hex, "{byte:02x}").expect("string");
    }
    hex
}

pub(super) fn run(store: &DomainStore) -> Result<Value> {
    let db = store.reader();
    let through = store.layout().through;
    let head = db.pin(None)?;
    let before = store.io();
    let prior = store.directory_io();
    let initial_cells = store.cell_io();
    let initial_addresses = store.pack_io();
    let mut hash = Sha256::new();
    let mut times = Vec::new();
    let start = Instant::now();
    for seq in 1..=through {
        let t = Instant::now();
        let v = point(store, seq)?;
        times.push(elapsed(t));
        add(&mut hash, json!(v))?;
    }
    let point_us = elapsed(start);
    let io = store.io().since(before);
    let post = store.directory_io();
    let post_cells = store.cell_io();
    let post_addresses = store.pack_io();
    let proof = db.tier_proofs()?;
    times.sort_unstable();
    let mut after = 0;
    let mut feed = Sha256::new();
    let mut payload = 0;
    let stamp = Instant::now();
    while after < head.sequence {
        let page = db.feed(head, after, Default::default())?;
        if page.items.is_empty() {
            return Err("feed stopped before pinned head".into());
        }
        for tx in page.items {
            if tx.sequence != after + 1 || tx.store_id != head.store_id || tx.events.len() != 1 {
                return Err("inconsistent generated transaction".into());
            }
            payload += tx.events[0]
                .operation
                .payload()
                .ok_or("generated put missing")?
                .len() as u64;
            add(&mut feed, json!(tx))?;
            after += 1;
        }
    }
    let mut cursor = 0;
    let mut checked = 0;
    let mut logical = 0;
    loop {
        let page = db.audit_page(head, cursor, Default::default())?;
        checked += page.transactions as u64;
        logical += page.logical_payload_bytes;
        match page.next {
            None => break,
            Some(next) if next > cursor => cursor = next,
            _ => return Err("audit cursor did not advance".into()),
        }
    }
    if checked != head.sequence || logical != payload || db.info()?.logical_payload_bytes != payload
    {
        return Err("feed and logical audit disagree".into());
    }
    let mut value = json!({"points":through,"point_sha256":digest(hash),"feed_sha256":digest(feed),
        "transactions":checked,"logical_bytes":logical,"point_io":io,"point_us":point_us,
        "point_p95_us":times[(times.len()*95).div_ceil(100)-1],"proof":proof,
        "feed_audit_us":elapsed(stamp),"feed_audit_io":store.io().since(before).since(io)});
    if let (Some(a), Some(b)) = (prior, post) {
        value["point_directory"] =
            json!({"reads":b.route_reads-a.route_reads,"bytes":b.route_bytes-a.route_bytes});
    }
    if let (Some(start), Some(end)) = (initial_cells, post_cells) {
        value["point_cells"] = json!(end.since(start));
    }
    if let (Some(start), Some(end)) = (initial_addresses, post_addresses) {
        value["point_addresses"] =
            json!({"reads":end.reads-start.reads,"row_bytes":end.row_bytes-start.row_bytes});
    }
    Ok(value)
}
