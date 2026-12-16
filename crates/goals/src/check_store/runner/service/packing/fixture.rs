//! One twelve-commit history over three keys, sealed in two six-row ranges.
//! The first put of each key in a range is independent; the second is a small
//! edit of the same payload, so only the anchored representation can win.
use super::super::history::write;
use super::super::transport::PackingHost;
use super::super::{Host, Result, Run, ensure, invalid, model};
use crate::bench_server::{
    frame_inventory,
    placement::Status as Sealed,
    protocol::{Partition, StoreId, TIER_READ_FRAME},
};
use crate::check_store::compare::parse_store_id;
use crate::check_store::plan::{MutationSpec, Op, Plan, SCHEMA};
use crate::check_store::process::sha256_file;
use crate::check_store::runner::branches::Local;
use crate::check_store::runner::support::{self, path_string};
use crate::check_store::{packing as evidence, tier as placed, tier_read};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

const NAMESPACE: &str = "packing";
const KEYS: [&str; 3] = ["a", "b", "c"];
const PREFIX: &str = "qzbpack ";
const SIZE: usize = 2048 - PREFIX.len();
const EDITS: usize = 16;
const ALPHABET: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

pub(super) struct Fixture {
    pub view: Local,
    pub store: [u8; 16],
    pub control: String,
    pub independent: String,
    pub temporal: String,
    pub local: String,
    pub control_dir: String,
    pub independent_dir: String,
    pub temporal_dir: String,
    pub requests: Vec<Value>,
    pub receipts: Vec<Value>,
}

pub(super) fn seal() -> Partition {
    Partition {
        rows: evidence::ROWS,
        hot_rows: 0,
        interval_ms: 2,
    }
}

fn empty_plan() -> Plan {
    Plan {
        schema: SCHEMA.into(),
        documents: Vec::new(),
        commits: Vec::new(),
        index_after: 0,
        queries: Vec::new(),
    }
}

fn step(state: u64) -> u64 {
    let mut x = state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}

fn fresh(seed: u64) -> String {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut text = String::with_capacity(PREFIX.len() + SIZE);
    text.push_str(PREFIX);
    for _ in 0..SIZE {
        state = step(state);
        text.push(char::from(ALPHABET[(state % 62) as usize]));
    }
    text
}

fn edited(base: &str) -> String {
    let start = PREFIX.len() + SIZE / 2;
    let mut chars: Vec<char> = base.chars().collect();
    let mut state = 0x5eed_1234_9abc_def1u64;
    for place in chars[start..start + EDITS].iter_mut() {
        state = step(state);
        *place = char::from(ALPHABET[(state % 62) as usize]);
    }
    chars.into_iter().collect()
}

/// Odd rounds edit the same key's put three positions earlier.
pub(super) fn text(key: usize, round: u64) -> String {
    let seed = 0x51 + key as u64 * 977 + (round / 2) * 7_919;
    let base = fresh(seed);
    if round.is_multiple_of(2) {
        base
    } else {
        edited(&base)
    }
}

fn mutation(entity: &str, event_time: i64, payload: &str) -> MutationSpec {
    MutationSpec {
        entity: entity.into(),
        op: Op::Put,
        event_time: Some(event_time),
        text: Some(payload.into()),
        reason: None,
    }
}

fn directory(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    path_string(&path)
}

/// A verified copy of one store: backup, verify and restore into a fresh path.
pub(in crate::check_store::runner::service) fn copy_store(
    run: &mut Run<'_>,
    source: &str,
    name: &str,
    destination: &str,
) -> Result<()> {
    let package = path_string(&Path::new(&run.session.work).join(format!("{name}-package")))?;
    let saved = run
        .cmd(vec!["backup".into(), source.into(), package.clone()])?
        .0;
    let verified = run.cmd(vec!["verify".into(), package.clone()])?.0;
    let (_, bytes, digest) = support::backup_report(&saved).map_err(GoalError::Invalid)?;
    let original = sha256_file(&Path::new(source).join("store.qdb"))?;
    ensure(
        saved == verified && original == (digest, bytes),
        "the packing backup differs from its source",
    )?;
    let restored = run
        .cmd(vec!["restore".into(), package, destination.into()])?
        .0;
    ensure(
        restored == saved && sha256_file(&Path::new(destination).join("store.qdb"))? == original,
        "the matched packing copies are not byte-identical",
    )
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let work = Path::new(&run.session.work).to_path_buf();
        let root = path_string(&work.join(NAMESPACE))?;
        let init = run.cmd(vec!["init".into(), root.clone()])?.0;
        let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
        ensure(
            init["info"]["head"] == json!(0) && init["info"]["events"] == json!(0),
            "the packing store is not empty",
        )?;
        let mut f = Self {
            view: Local::main(empty_plan(), store),
            store,
            control: path_string(&work.join("packing-control"))?,
            independent: path_string(&work.join("packing-independent"))?,
            temporal: path_string(&work.join("packing-temporal"))?,
            local: path_string(&work.join("packing-local"))?,
            control_dir: String::new(),
            independent_dir: String::new(),
            temporal_dir: String::new(),
            requests: Vec::new(),
            receipts: Vec::new(),
        };
        let server = Host::plain(run, &root, store, "packing-write.log")?;
        let mut peer = server.connect()?;
        for n in 1..=evidence::HEAD {
            f.commit(&mut peer, n)?;
        }
        let sealed = Sealed::parse(peer.rpc(json!({"op":"partitions"}))?)?;
        ensure(
            sealed.head == evidence::HEAD && sealed.through == 0 && sealed.batches == 0,
            "the unsealed fixture already moved a range",
        )?;
        server.finish(run)?;
        for (name, destination) in [
            ("packing-control", f.control.clone()),
            ("packing-independent", f.independent.clone()),
            ("packing-temporal", f.temporal.clone()),
            ("packing-local", f.local.clone()),
        ] {
            copy_store(run, &root, name, &destination)?;
        }
        f.control_dir = directory(run, "packing-control-external")?;
        f.independent_dir = directory(run, "packing-independent-external")?;
        f.temporal_dir = directory(run, "packing-temporal-external")?;
        Ok(f)
    }

    /// One acknowledged put, checked against the independent replay.
    fn commit(&mut self, peer: &mut super::super::Peer, n: u64) -> Result<()> {
        let index = (n as usize - 1) % KEYS.len();
        let round = (n - 1) / KEYS.len() as u64;
        let entity = format!("/{NAMESPACE}/{}", KEYS[index]);
        let id = format!("{NAMESPACE}/{n}");
        let payload = text(index, round);
        let event_time = 700 + n as i64;
        let (request, receipt) = write(peer, self.store, &id, &entity, event_time, &payload, n)?;
        let pin = peer.rpc(json!({"op":"pin","branch":"main"}))?;
        ensure(
            pin == self.view.cut(n),
            "an acknowledged put is not visible",
        )?;
        let point =
            peer.rpc(json!({"op":"point","cut":pin,"entity":entity,"selector":"latest"}))?;
        self.view.append(
            &id,
            vec![mutation(&entity, event_time, &payload)],
            json!({"main":n,"serial":0}),
        );
        let replay = model::replay(&self.view.plan, n as usize)?;
        let version = model::point(&replay, n, &entity, model::Selection::Latest)?
            .ok_or_else(|| invalid("an acknowledged put is missing from replay"))?;
        ensure(
            point == self.view.version(&version),
            "the written payload differs from replay",
        )?;
        self.requests.push(request);
        self.receipts.push(receipt);
        Ok(())
    }

    pub(super) fn entity(key: &str) -> String {
        format!("/{NAMESPACE}/{key}")
    }

    pub(super) fn term() -> &'static str {
        "qzbpack"
    }
}

/// Start one packing binding: `dir` selects the external route, otherwise the
/// sealed ranges stay in the single store file.
pub(super) fn host(
    run: &Run<'_>,
    root: &str,
    store: [u8; 16],
    dir: Option<&str>,
    mode: &str,
    read: Option<&str>,
    log: &str,
) -> Result<Host> {
    Host::packing(
        run,
        root,
        store,
        PackingHost {
            seal: &seal(),
            dir: dir.map(Path::new),
            mode,
            read,
        },
        log,
    )
}

pub(super) fn status(peer: &mut super::super::Peer, store: [u8; 16]) -> Result<evidence::Status> {
    let status = evidence::Status::parse(peer.packing()?)?;
    ensure(
        status.store_id == store,
        "packing reply names another store",
    )?;
    Ok(status)
}

/// Poll the sealed prefix up to the exact fixture head.
pub(super) fn wait_sealed(peer: &mut super::super::Peer, store: [u8; 16]) -> Result<Sealed> {
    Sealed::wait(peer, &seal(), store, evidence::HEAD)
}

/// Poll until both sealed ranges are externally routed.
pub(super) fn wait_routed(
    peer: &mut super::super::Peer,
    store: [u8; 16],
) -> Result<placed::Status> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = placed::Status::parse(peer.tier()?)?;
        ensure(status.store_id == store, "tier status names another store")?;
        ensure(
            status.through <= evidence::HEAD,
            "the routed prefix jumped past the fixture",
        )?;
        if status.through == evidence::HEAD
            && status.partitions == evidence::RANGES
            && status.moves == evidence::RANGES
            && !status.pending
        {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            "the sealed prefix was not routed to its directory",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The frame index must cover the whole routed prefix before a dependent read.
pub(super) fn wait_index(
    peer: &mut super::super::Peer,
    store: [u8; 16],
) -> Result<tier_read::Status> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = tier_read::Status::parse(peer.tier_reads()?)?;
        ensure(
            status.store_id == store && status.mode == TIER_READ_FRAME,
            "the frame index names another store or read mode",
        )?;
        ensure(
            status.through <= evidence::HEAD && status.external_through <= evidence::HEAD,
            "frame coverage jumped past the fixture",
        )?;
        if status.through == evidence::HEAD && status.external_through == evidence::HEAD {
            return Ok(status);
        }
        ensure(
            Instant::now() < end,
            "the frame index did not cover the routed prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The flat frame-read counters, without waiting for more coverage.
pub(super) fn reads(peer: &mut super::super::Peer, store: [u8; 16]) -> Result<tier_read::Status> {
    let status = tier_read::Status::parse(peer.tier_reads()?)?;
    ensure(
        status.store_id == store,
        "the frame-read counters name another store",
    )?;
    Ok(status)
}

/// One stored frame of the packed copy, read from the external objects.
pub(super) struct Won {
    pub codec: u8,
    pub stored: u64,
    pub anchor: Option<u64>,
    pub digest: [u8; 32],
}

pub(super) fn inspect(dir: &str, store: [u8; 16]) -> Result<Vec<Won>> {
    let inventory =
        frame_inventory::inspect(Path::new(dir), StoreId(store), evidence::HEAD as usize)?;
    ensure(
        inventory.transactions == evidence::HEAD
            && inventory.ranges == evidence::RANGES
            && inventory.objects.iter().map(|o| o.1).eq([6, 12])
            && inventory.frames.len() == inventory.sizes.len()
            && inventory.frames.len() as u64 == evidence::HEAD,
        "the external inventory is not the sealed fixture",
    )?;
    let won: Vec<Won> = inventory
        .frames
        .iter()
        .zip(&inventory.sizes)
        .map(|(frame, (size, _))| Won {
            codec: frame.codec,
            stored: *size,
            anchor: frame.anchor,
            digest: frame.stored_hash,
        })
        .collect();
    let mut seen = std::collections::BTreeSet::new();
    ensure(
        won.iter().all(|frame| seen.insert(frame.digest)),
        "two stored frames share a whole-frame digest",
    )?;
    Ok(won)
}

pub(super) fn total(won: &[Won]) -> Result<u64> {
    won.iter()
        .try_fold(0u64, |sum, frame| sum.checked_add(frame.stored))
        .ok_or_else(|| invalid("the stored frame total overflowed"))
}

/// The durable stored frame bytes printed by `status ROOT`.
pub(super) fn stored(run: &mut Run<'_>, root: &str, store: [u8; 16]) -> Result<u64> {
    let value = run.cmd(vec!["status".into(), root.into()])?.0;
    let info = value.get("info").unwrap_or(&value);
    ensure(
        info["store_id"] == json!(store) && info["head"] == json!(evidence::HEAD),
        "the packing store lost its identity or head",
    )?;
    support::u64_of(info, "stored_frame_bytes").map_err(GoalError::Invalid)
}

pub(super) fn frames(peer: &mut super::super::Peer) -> Result<(u64, u64)> {
    let info: crate::bench_server::protocol::StoreInfo =
        serde_json::from_value(peer.rpc(json!({"op":"info"}))?)
            .map_err(|error| invalid(&format!("info reply is not valid: {error}")))?;
    Ok((info.head, info.stored_frame_bytes))
}
