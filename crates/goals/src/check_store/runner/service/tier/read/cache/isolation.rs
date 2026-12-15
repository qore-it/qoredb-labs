//! Feeds, audits, forced scans and local reads never touch the proof cache.
use super::shared::{cache, cold, open, proof_free};
use super::{Fixture, Result, Run, ensure, history, status};
use serde_json::{Value, json};

pub(super) struct Isolation {
    pub reads: u64,
    pub events: u64,
}

fn page(peer: &mut super::Peer, f: &Fixture, probe: Value) -> Result<()> {
    let expected = f.history.expected(&probe)?;
    ensure(
        status::page(peer, probe)? == expected,
        "an uncached read differs from replay",
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Isolation> {
    let (root, dir) = proof_free(run, f, "tiercache-isolation")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-isolation.log")?;
    let mut peer = server.connect()?;
    let idle = cache(&mut peer, f.store)?;
    ensure(cold(&idle), "the isolation probe did not start cold")?;
    let cut = f.history.view.cut(12);

    page(
        &mut peer,
        f,
        json!({"op":"feed","cut":cut,"after":0,
            "limits":{"rows":64,"bytes":8*1024*1024,"examined":256}}),
    )?;
    page(
        &mut peer,
        f,
        json!({"op":"search","cut":cut,"text":"qztierread",
            "options":{"selector":"latest","rows":256,"scan":true}}),
    )?;
    let audit = peer.rpc(json!({"op":"audit","cut":cut,"after":0,
        "limits":{"rows":64,"bytes":8*1024*1024,"examined":256}}))?;
    ensure(
        audit["transactions"] == json!(12)
            && audit["events"] == json!(12)
            && audit.get("next") == Some(&Value::Null)
            && audit["decoded_bytes"].as_u64().is_some_and(|n| n > 0),
        "the audit did not verify the whole sealed history",
    )?;

    let payload = "qztiercache hot";
    history::write(
        &mut peer,
        f.store,
        "tiercache/hot",
        "/tiercache/hot",
        901,
        payload,
        13,
    )?;
    let hot = peer.rpc(json!({"op":"point","cut":f.history.view.cut(13),
        "entity":"/tiercache/hot","selector":"latest"}))?;
    ensure(
        hot["id"]["transaction"] == json!(13) && hot["operation"]["payload"] == json!(payload),
        "the hot local point returned the wrong transaction",
    )?;

    let after = cache(&mut peer, f.store)?;
    ensure(
        cold(&after),
        "a feed, audit, forced scan or local read polluted the cache",
    )?;
    let reads = status::Status::read(&mut peer)?;
    ensure(
        reads.frame_reads == 0
            && reads.whole_reads > 0
            && reads.mode == crate::bench_server::protocol::TIER_READ_AUTO,
        "uncached whole reads were counted as selected frames",
    )?;
    server.finish(run)?;
    Ok(Isolation {
        reads: 4,
        events: after.hits + after.misses + after.admissions + after.resident_ranges,
    })
}
