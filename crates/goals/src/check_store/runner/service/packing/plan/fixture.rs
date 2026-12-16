//! One seeded store of three near copies, copied byte-for-byte into every
//! studied representation before any of them appends the triggering writes.
use super::super::super::history::write;
use super::super::super::{Host, Peer, Result, Run, ensure, invalid};
use super::super::fixture::copy_store;
use crate::bench_server::{
    frame_inventory,
    placement::Status as Sealed,
    process::SocketDir,
    protocol::{Partition, StoreId, TIER_READ_FRAME},
};
pub(super) use crate::check_store::packing_plan::{HEAD, HOT_ROWS, RANGES, ROWS, THROUGH};
use crate::check_store::plan::{MutationSpec, Op, SCHEMA};
use crate::check_store::tier_read;
use crate::check_store::{compare::parse_store_id, plan::Plan, runner::branches::Local};
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

pub(super) use crate::check_store::packing_plan::model::{ENTITY, texts};

pub(in crate::check_store::runner::service) struct Fixture {
    pub store: [u8; 16],
    pub view: Local,
    pub compact: String,
    pub control: String,
    pub temporal: String,
    pub planned: String,
    pub adaptive: String,
    pub cold: String,
    pub modes: String,
    pub dirs: [String; 6],
    pub texts: [String; 6],
}

#[derive(Clone, Copy)]
pub(super) struct Won {
    pub codec: u8,
    pub stored: u64,
    pub anchor: Option<u64>,
    pub digest: [u8; 32],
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

fn mutation(payload: &str, event_time: i64) -> MutationSpec {
    MutationSpec {
        entity: ENTITY.into(),
        op: Op::Put,
        event_time: Some(event_time),
        text: Some(payload.into()),
        reason: None,
    }
}

pub(in crate::check_store::runner::service) fn policy() -> Partition {
    Partition {
        rows: ROWS,
        hot_rows: HOT_ROWS,
        interval_ms: 2,
    }
}

fn directory(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    super::super::super::super::support::path_string(&path)
}

pub(super) fn host(
    run: &Run<'_>,
    root: &str,
    store: [u8; 16],
    dir: Option<&str>,
    mode: &str,
    read: Option<&str>,
    log: &str,
) -> Result<Host> {
    use super::super::super::transport::{Host as Launcher, PackingHost};
    Launcher::packing(
        run,
        root,
        store,
        PackingHost {
            seal: &policy(),
            dir: dir.map(Path::new),
            mode,
            read,
        },
        log,
    )
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let work = Path::new(&run.session.work).to_path_buf();
        let root = super::super::super::super::support::path_string(&work.join("packing-plan"))?;
        let init = run.cmd(vec!["init".into(), root.clone()])?.0;
        let store = parse_store_id(&init["info"]["store_id"]).map_err(GoalError::Invalid)?;
        ensure(
            init["info"]["head"] == json!(0) && init["info"]["events"] == json!(0),
            "the plan store is not empty",
        )?;
        let texts = texts();
        let server = Host::plain(run, &root, store, "packing-plan-seed.log")?;
        let mut peer = server.connect()?;
        for seq in 1..=3 {
            let text = &texts[seq as usize - 1];
            let (_, receipt) = write(
                &mut peer,
                store,
                &format!("packingplan/{seq}"),
                ENTITY,
                700 + seq as i64,
                text,
                seq,
            )?;
            ensure(
                receipt["sequence"] == json!(seq) && receipt["events"] == json!(1),
                "the plan seed write was not acknowledged",
            )?;
            ensure(
                peer.rpc(json!({"op":"pin","branch":"main"}))?["sequence"] == json!(seq),
                "a plan seed write is not visible",
            )?;
        }
        server.finish(run)?;

        let base = Path::new(&run.session.work).to_path_buf();
        let path = |name: &str| super::super::super::super::support::path_string(&base.join(name));
        let compact = path("plan-compact")?;
        let control = path("plan-control")?;
        let temporal = path("plan-temporal")?;
        let planned = path("plan-planned")?;
        let adaptive = path("plan-adaptive")?;
        let cold = path("plan-cold")?;
        for (index, name) in [&compact, &control, &temporal, &planned, &adaptive, &cold]
            .into_iter()
            .enumerate()
        {
            copy_store(run, &root, &format!("plan-copy-{index}"), name)?;
        }
        let modes = path("plan-modes")?;
        copy_store(run, &root, "plan-copy-modes", &modes)?;
        let dirs = [
            directory(run, "plan-compact-external")?,
            directory(run, "plan-control-external")?,
            directory(run, "plan-temporal-external")?,
            directory(run, "plan-planned-external")?,
            directory(run, "plan-adaptive-external")?,
            directory(run, "plan-cold-external")?,
        ];
        let mut view = Local::main(empty_plan(), store);
        for (index, text) in texts.iter().enumerate() {
            let seq = index as u64 + 1;
            view.append(
                &format!("packingplan/{seq}"),
                vec![mutation(text, 700 + seq as i64)],
                json!({"main":seq,"serial":0}),
            );
        }
        Ok(Self {
            store,
            view,
            compact,
            control,
            temporal,
            planned,
            adaptive,
            cold,
            modes,
            dirs,
            texts,
        })
    }

    pub(in crate::check_store::runner::service) fn append(
        &self,
        peer: &mut Peer,
        n: u64,
    ) -> Result<Value> {
        let text = &self.texts[n as usize - 1];
        let (_, receipt) = write(
            peer,
            self.store,
            &format!("packingplan/{n}"),
            ENTITY,
            700 + n as i64,
            text,
            n,
        )?;
        ensure(
            receipt["sequence"] == json!(n) && receipt["events"] == json!(1),
            "a plan write was not acknowledged",
        )?;
        ensure(
            peer.rpc(json!({"op":"pin","branch":"main"}))?["sequence"] == json!(n),
            "a plan write is not visible",
        )?;
        Ok(receipt)
    }

    pub(super) fn cut(&self, at: u64) -> Value {
        self.view.cut(at)
    }
}

pub(in crate::check_store::runner::service) fn wait_sealed(
    peer: &mut Peer,
    store: [u8; 16],
) -> Result<Sealed> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = Sealed::parse(peer.rpc(json!({"op":"partitions"}))?)?;
        ensure(
            status.store_id == store && status.head == HEAD && status.through <= THROUGH,
            "the plan seal names another store or jumped its head",
        )?;
        if status.through == THROUGH
            && status.partitions == RANGES
            && status.batches == RANGES
            && !status.pending
        {
            return Ok(status);
        }
        ensure(Instant::now() < end, "the plan range was not sealed")?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(in crate::check_store::runner::service) fn wait_routed(
    peer: &mut Peer,
    store: [u8; 16],
) -> Result<()> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = crate::check_store::tier::Status::parse(peer.tier()?)?;
        ensure(
            status.store_id == store && status.head == HEAD,
            "tier status names another store or head",
        )?;
        if status.through == THROUGH && status.sealed_partitions == RANGES && !status.pending {
            return Ok(());
        }
        ensure(
            status.through <= THROUGH && Instant::now() < end,
            "the sealed plan range was not routed",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn wait_index(peer: &mut Peer, store: [u8; 16]) -> Result<tier_read::Status> {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        let status = tier_read::Status::parse(peer.tier_reads()?)?;
        ensure(
            status.store_id == store && status.mode == TIER_READ_FRAME,
            "the frame index names another store or read mode",
        )?;
        if status.through == THROUGH && status.external_through == THROUGH {
            return Ok(status);
        }
        ensure(
            status.through <= THROUGH && Instant::now() < end,
            "the frame index did not cover the sealed range",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn reads(peer: &mut Peer, store: [u8; 16]) -> Result<tier_read::Status> {
    let status = tier_read::Status::parse(peer.tier_reads()?)?;
    ensure(
        status.store_id == store,
        "the frame-read counters name another store",
    )?;
    Ok(status)
}

pub(super) fn inspect(dir: &str, store: [u8; 16]) -> Result<Vec<Won>> {
    let inventory = frame_inventory::inspect(Path::new(dir), StoreId(store), HEAD as usize)?;
    ensure(
        inventory.transactions == THROUGH
            && inventory.ranges == RANGES
            && inventory.objects.iter().map(|o| o.1).eq([ROWS as u64])
            && inventory.frames.len() as u64 == THROUGH
            && inventory.frames.len() == inventory.sizes.len(),
        "the external inventory is not the three-frame plan range",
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
        "two plan frames share a whole-frame digest",
    )?;
    Ok(won)
}

pub(super) fn lengths(won: &[Won]) -> Result<[u64; ROWS]> {
    ensure(won.len() == ROWS, "the plan inventory is not three frames")?;
    let mut lengths = [0; ROWS];
    for (slot, frame) in lengths.iter_mut().zip(won) {
        *slot = frame.stored;
    }
    Ok(lengths)
}

pub(super) fn total(won: &[Won]) -> Result<u64> {
    won.iter()
        .try_fold(0u64, |sum, frame| sum.checked_add(frame.stored))
        .ok_or_else(|| invalid("the plan stored total overflowed"))
}

pub(super) fn status(peer: &mut Peer) -> Result<crate::check_store::packing::Status> {
    crate::check_store::packing::Status::parse(peer.packing()?)
}

pub(super) fn plan(
    peer: &mut Peer,
    store: [u8; 16],
) -> Result<crate::check_store::packing_plan::Plan> {
    let plan = crate::check_store::packing_plan::Plan::parse(peer.packing_plan()?)?;
    ensure(plan.store_id == store, "the plan reply names another store")?;
    Ok(plan)
}

pub(super) fn sockets(run: &Run<'_>) -> Result<SocketDir> {
    SocketDir::create(Path::new(&run.session.work))
}
