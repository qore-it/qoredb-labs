//! New sealed transfers publish their proofs atomically after the legacy catch-up.
use super::super::super::transport::FrameBinding;
use super::super::super::{Host, Peer, Result, Run, ensure, history::write};
use super::fixture::{Fixture, fresh};
use super::status::{self, Status};
use crate::bench_server::protocol::{Partition, TIER_READ_FRAME, Tier};
use crate::check_store::tier as evidence;
use crate::check_store::tier_read::{FAST_MS, PUBLISHED_HEAD, PUBLISHED_RANGES};
use serde_json::Value;
use std::path::Path;

pub(super) struct Published {
    pub status: Status,
    pub lag: u64,
    pub points: u64,
    pub matches: u64,
    pub outcome_frame_reads: u64,
    pub outcome_whole_reads: u64,
    pub outcome_matches: u64,
}

const WORDS: [&str; 3] = ["red", "blue", "green"];

fn commit(writer: &mut Peer, f: &Fixture, n: u64) -> Result<()> {
    let index = (n as usize - 1) % 3;
    let entity = format!("/tierread/{}", ["a", "b", "c"][index]);
    let payload = format!("qztierread {} item{n}", WORDS[index]);
    write(
        writer,
        f.store,
        &format!("tierread/{n}"),
        &entity,
        900 + n as i64,
        &payload,
        n,
    )?;
    Ok(())
}

fn verify(version: &Value, entity: &str, n: u64) -> Result<()> {
    let index = (n as usize - 1) % 3;
    ensure(
        version["entity"] == serde_json::json!(entity)
            && version["id"]["transaction"] == serde_json::json!(n)
            && version["operation"]["payload"]
                == serde_json::json!(format!("qztierread {} item{n}", WORDS[index])),
        "a published point did not return its stored transaction",
    )
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Published> {
    let (root, dir) = fresh(run, &f.root, &f.dir, "tierread-publish")?;
    let seal = Partition {
        rows: evidence::ROWS,
        hot_rows: 0,
        interval_ms: 1,
    };
    let tier = Tier {
        interval_ms: FAST_MS,
        paused: false,
    };
    let server = Host::sealed_tiered_read(
        run,
        &root,
        f.store,
        &seal,
        FrameBinding {
            dir: Path::new(&dir),
            policy: tier,
            mode: TIER_READ_FRAME,
        },
        "read-publish.log",
    )?;
    ensure(
        server.ready().tier_read.as_deref() == Some(TIER_READ_FRAME),
        "readiness did not echo the sealed frame mode",
    )?;
    let mut peer = server.connect()?;
    for n in evidence::SEALED + 1..=evidence::SEALED + 6 {
        commit(&mut peer, f, n)?;
    }

    // One guarded decision whose transaction lands in the last new range.
    let id = "tierread/guarded";
    let base = peer.rpc(serde_json::json!({"op":"begin","id":id}))?;
    ensure(
        base["sequence"] == serde_json::json!(evidence::SEALED + 6),
        "wrong guarded transaction base",
    )?;
    let mutation = serde_json::json!({"entity":"/tierread/g","event_time":900,
        "operation":{"kind":"put","payload":"qztierread guarded"}});
    ensure(
        peer.rpc(serde_json::json!({"op":"tx_write","mutation":mutation}))? == true,
        "guarded write was not staged",
    )?;
    let recorded = peer.rpc(serde_json::json!({"op":"tx_commit"}))?;
    ensure(
        recorded["status"] == "committed"
            && recorded["sequence"] == serde_json::json!(evidence::SEALED + 7),
        "the guarded transaction did not commit",
    )?;
    for n in evidence::SEALED + 8..=PUBLISHED_HEAD {
        commit(&mut peer, f, n)?;
    }

    let waited = status::wait(
        &mut peer,
        f.store,
        TIER_READ_FRAME,
        PUBLISHED_HEAD,
        PUBLISHED_HEAD,
    )?;
    let published = waited.status;
    ensure(
        waited.lag == 0,
        "a transferred range appeared without its verified proof",
    )?;
    ensure(
        published.external_through == PUBLISHED_HEAD
            && published.external_ranges == PUBLISHED_RANGES
            && published.through == PUBLISHED_HEAD
            && published.ranges == PUBLISHED_RANGES
            && published.proof_bytes == 40 * PUBLISHED_RANGES + 36 * PUBLISHED_HEAD
            && !published.pending
            && published.built_ranges == PUBLISHED_RANGES
            && published.built_transactions == PUBLISHED_HEAD
            && published.backfill_bytes == f.inventory.object_bytes,
        "catch-up and atomic publication did not build every promised proof",
    )?;

    // The recorded decision is read from its single covered transaction.
    let before = Status::read(&mut peer)?;
    let outcome = peer.rpc(serde_json::json!({"op":"outcome","id":id}))?;
    ensure(
        outcome == recorded,
        "the guarded outcome changed after publication",
    )?;
    let after = Status::read(&mut peer)?;
    ensure(
        after.frame_reads.checked_sub(before.frame_reads) == Some(1)
            && after.whole_reads == before.whole_reads,
        "an outcome lookup did not read exactly one verified transaction",
    )?;
    let outcome_frame_reads = after.frame_reads - before.frame_reads;
    let outcome_whole_reads = after.whole_reads - before.whole_reads;

    let mut points = 0u64;
    let mut matches = 0u64;
    for (cut, entity, n) in [
        (evidence::SEALED + 3, "/tierread/a", evidence::SEALED + 1),
        (evidence::SEALED + 6, "/tierread/b", evidence::SEALED + 5),
        (PUBLISHED_HEAD, "/tierread/c", PUBLISHED_HEAD),
    ] {
        let cut = f.history.view.cut(cut);
        let probe = status::point(&cut, entity);
        let version = peer.rpc(probe)?;
        verify(&version, entity, n)?;
        points += 1;
        matches += 1;
    }
    let checked = Status::read(&mut peer)?;
    ensure(
        checked.frame_reads.checked_sub(after.frame_reads) == Some(points)
            && checked.whole_reads == after.whole_reads,
        "newly published points did not use only their verified frames",
    )?;
    server.finish(run)?;
    let durable = status::durable(run, &root, &dir)?;
    ensure(
        durable == published.durable(),
        "the durable proof index differs from the published accounting",
    )?;
    Ok(Published {
        status: published,
        lag: waited.lag,
        points,
        matches,
        outcome_frame_reads,
        outcome_whole_reads,
        outcome_matches: 1,
    })
}
