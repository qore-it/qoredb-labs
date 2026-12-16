//! One sealed history of sixteen unequal one-position ranges, its private
//! copies, and the physical placement evidence read back from the files.
use super::super::history;
use super::super::transport::PlacementLaunch;
use super::super::{Host, Peer, Result, Run, ensure, invalid};
use crate::bench_server::frame_inventory::{self, Inventory};
use crate::bench_server::placement::Status as SealedStatus;
use crate::bench_server::protocol::{Partition, Tier};
use crate::check_store::model::{self, Selection};
use crate::check_store::placement::seed::{entity, payload};
use crate::check_store::placement::{self, Policy, Reported};
use crate::check_store::plan::{MutationSpec, Op};
use crate::check_store::runner::support::path_string;
use crate::check_store::tier_code;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

mod files;
pub(crate) use files::*;

const WAIT: Duration = Duration::from_secs(40);

/// The seal policy: one transaction per range, everything sealed.
pub(crate) fn seal() -> Partition {
    Partition {
        rows: 1,
        hot_rows: 0,
        interval_ms: 2,
    }
}

pub(crate) fn policy() -> Tier {
    Tier {
        interval_ms: 1,
        paused: false,
    }
}

pub(crate) fn paused() -> Tier {
    Tier {
        interval_ms: 25,
        paused: true,
    }
}

/// The generated history and its independent replay oracle.
pub(crate) struct Fixture {
    pub store: [u8; 16],
    pub history: history::History,
    /// The store sealed to the routed prefix only, for the growth probe.
    pub growth: String,
    /// The store with every position sealed.
    pub root: String,
}

impl Fixture {
    pub(crate) fn create(run: &mut Run<'_>) -> Result<Self> {
        let mut history = history::History::create(run, "placement", "qzplace")?;
        let root = path_string(&Path::new(&run.session.work).join("placement"))?;
        let store = history.store;
        seal_phase(
            run,
            &root,
            store,
            1..=placement::PARTIAL,
            &mut history,
            "placement-seal.log",
        )?;
        let growth = copy_run(run, &root, "placement-growth-store")?;
        seal_phase(
            run,
            &root,
            store,
            placement::PARTIAL + 1..=placement::RANGES,
            &mut history,
            "placement-seal-tail.log",
        )?;
        Ok(Self {
            store,
            history,
            growth,
            root,
        })
    }

    /// A private byte-identical copy of the fully sealed store.
    pub(crate) fn copy(&self, run: &Run<'_>, name: &str) -> Result<String> {
        copy_run(run, &self.root, name)
    }

    /// The newest version of one position's entity, replayed independently.
    pub(crate) fn expected(&self, at: u64) -> Result<Value> {
        let replay = model::replay(&self.history.view.plan, at as usize)?;
        Ok(model::point(&replay, at, &entity(at), Selection::Latest)?
            .map(|version| self.history.view.version(&version))
            .unwrap_or(Value::Null))
    }
}

/// One sealing phase: acknowledge the sealed positions and wait for the seal.
fn seal_phase(
    run: &mut Run<'_>,
    root: &str,
    store: [u8; 16],
    positions: std::ops::RangeInclusive<u64>,
    history: &mut history::History,
    log: &str,
) -> Result<()> {
    let server = Host::partitioned(run, root, store, &seal(), log)?;
    let mut peer = server.connect()?;
    for n in positions.clone() {
        write(history, &mut peer, n)?;
    }
    wait_sealed(&mut peer, store, *positions.end())?;
    server.finish(run)
}

/// A private byte-identical copy of one store directory.
pub(crate) fn copy_run(run: &Run<'_>, source: &str, name: &str) -> Result<String> {
    let dir = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&dir)?;
    std::fs::copy(Path::new(source).join("store.qdb"), dir.join("store.qdb"))?;
    path_string(&dir)
}

/// One acknowledged variable-length write, checked against replay.
fn write(history: &mut history::History, peer: &mut Peer, n: u64) -> Result<()> {
    let name = entity(n);
    let text = payload(n);
    let (_, receipt) = history::write(
        peer,
        history.store,
        &format!("placement/{n}"),
        &name,
        700 + n as i64,
        &text,
        n,
    )?;
    let pin = peer.rpc(json!({"op":"pin","branch":"main"}))?;
    ensure(pin == history.view.cut(n), "acknowledged write not visible")?;
    let point = peer.rpc(json!({"op":"point","cut":pin,"entity":name,"selector":"latest"}))?;
    history.view.append(
        &format!("placement/{n}"),
        vec![MutationSpec {
            entity: name.clone(),
            op: Op::Put,
            event_time: Some(700 + n as i64),
            text: Some(text),
            reason: None,
        }],
        json!({"main":n,"serial":0}),
    );
    let replay = model::replay(&history.view.plan, n as usize)?;
    let version = model::point(&replay, n, &name, Selection::Latest)?
        .ok_or_else(|| invalid("acknowledged write missing from replay"))?;
    ensure(
        receipt["sequence"] == json!(n),
        "acknowledged sequence differs from the sealed position",
    )?;
    let expected = history.view.version(&version);
    ensure(
        point == expected,
        &format!("acknowledged write {n} differs from replay: {point} != {expected}"),
    )?;
    Ok(())
}

/// Poll the single-file sealer until every position is sealed.
pub(crate) fn wait_sealed(peer: &mut Peer, store: [u8; 16], target: u64) -> Result<()> {
    let end = Instant::now() + WAIT;
    let mut last = 0;
    loop {
        let status = SealedStatus::parse(peer.rpc(json!({"op":"partitions"}))?)?;
        ensure(status.store_id == store, "sealing names another store")?;
        ensure(status.through >= last, "the sealed prefix rewound")?;
        last = status.through;
        if status.through == target && status.partitions == target && !status.pending {
            return Ok(());
        }
        ensure(
            status.through <= target && Instant::now() < end,
            "online sealing did not reach the fixture prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// The durable placement reply, parsed and bound to this store.
pub(crate) fn report(peer: &mut Peer, store: [u8; 16]) -> Result<Reported> {
    let value = peer.code_placement()?;
    let reported =
        Reported::parse(value.clone()).map_err(|error| invalid(&format!("{error}: {value}")))?;
    reported.bound(store)?;
    Ok(reported)
}

/// Poll until the routed prefix reaches `target` without accepting a rewind.
pub(crate) fn wait_routed(peer: &mut Peer, store: [u8; 16], target: u64) -> Result<Reported> {
    let end = Instant::now() + WAIT;
    let mut last = 0;
    loop {
        let reported = report(peer, store)?;
        let through = reported.external_through;
        ensure(through >= last, "the routed prefix rewound between reads")?;
        last = through;
        if through == target {
            return Ok(reported);
        }
        ensure(
            through < target && Instant::now() < end,
            "the coded placement did not route its sealed prefix",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Re-send one already acknowledged position into another copy of the history.
fn replay_write(history: &history::History, peer: &mut Peer, n: u64) -> Result<()> {
    let (_, receipt) = history::write(
        peer,
        history.store,
        &format!("placement/{n}"),
        &entity(n),
        700 + n as i64,
        &payload(n),
        n,
    )?;
    ensure(
        receipt["sequence"] == json!(n),
        "a replayed write did not take its position",
    )
}

/// Seal the positions the routed copy does not hold yet, without moving them.
pub(crate) fn seal_remaining(run: &mut Run<'_>, f: &Fixture, root: &str, dir: &str) -> Result<()> {
    let server = host(
        run,
        root,
        f,
        dir,
        &Launch::policy(paused()).sealed(seal()),
        "placement-reseal.log",
    )?;
    let mut peer = server.connect()?;
    for n in placement::PARTIAL + 1..=placement::RANGES {
        replay_write(&f.history, &mut peer, n)?;
    }
    wait_sealed(&mut peer, f.store, placement::RANGES)?;
    server.finish(run)
}

/// Remove both slots of one coded group: every object survives on its triple.
pub(crate) fn withhold_group(dir: &str, group: u8) -> Result<()> {
    for bit in 0..2u8 {
        std::fs::remove_dir_all(slot_path(dir, 2 * group + bit))?;
    }
    Ok(())
}

/// The offline `status ROOT --code-layout --tier-code DIR` projection.
pub(crate) fn status(run: &mut Run<'_>, root: &str, dir: &str) -> Result<Reported> {
    let value = run
        .cmd(vec![
            "status".into(),
            root.into(),
            "--code-layout".into(),
            "--tier-code".into(),
            dir.into(),
        ])?
        .0;
    Reported::parse(value)
}

/// One point probe of the newest version at `at`, compared with replay.
pub(crate) fn answer(peer: &mut Peer, fixture: &Fixture, at: u64) -> Result<()> {
    let probe = json!({"op":"point","cut":fixture.history.view.cut(at),"entity":entity(at),
        "selector":"latest"});
    ensure(
        peer.rpc(probe)? == fixture.expected(at)?,
        "a coded placement changed a point answer",
    )
}

/// Every routed position, in order.
pub(crate) fn answers(peer: &mut Peer, fixture: &Fixture) -> Result<u64> {
    let mut answered = 0;
    for at in 1..=placement::RANGES {
        answer(peer, fixture, at)?;
        answered += 1;
    }
    Ok(answered)
}

/// The routed store opened by one coded placement launch.
pub(crate) struct Launch {
    pub tier: Tier,
    pub seal: Option<Partition>,
    pub mode: Option<String>,
}

impl Launch {
    pub(crate) fn policy(tier: Tier) -> Self {
        Self {
            tier,
            seal: None,
            mode: None,
        }
    }

    pub(crate) fn with(mut self, mode: &str) -> Self {
        self.mode = Some(mode.to_owned());
        self
    }

    /// Seal new positions with this window while the prefix stays routed.
    pub(crate) fn sealed(mut self, seal: Partition) -> Self {
        self.seal = Some(seal);
        self
    }
}

pub(crate) fn host(
    run: &mut Run<'_>,
    root: &str,
    fixture: &Fixture,
    dir: &str,
    launch: &Launch,
    log: &str,
) -> Result<Host> {
    Host::placed(
        run,
        root,
        fixture.store,
        Path::new(dir),
        PlacementLaunch {
            policy: &launch.tier,
            seal: launch.seal.as_ref(),
            mode: launch.mode.as_deref(),
        },
        log,
    )
}

/// A caller-provisioned binding: exactly eight real `slot-0`..`slot-7` dirs.
pub(crate) fn slots(run: &Run<'_>, name: &str) -> Result<String> {
    let path = Path::new(&run.session.work).join(name);
    std::fs::create_dir(&path)?;
    for slot in 0..tier_code::MEMBERS {
        std::fs::create_dir(path.join(format!("slot-{slot}")))?;
    }
    path_string(&path)
}

/// A byte-identical copy of one complete shard binding.
pub(crate) fn copy_dir(run: &Run<'_>, source: &str, name: &str) -> Result<String> {
    let target = slots(run, name)?;
    for slot in 0..tier_code::MEMBERS {
        for entry in std::fs::read_dir(slot_path(source, slot))? {
            let entry = entry?;
            if entry.file_type()?.is_file() {
                std::fs::copy(
                    entry.path(),
                    slot_path(&target, slot).join(entry.file_name()),
                )?;
            }
        }
    }
    Ok(target)
}

/// The digest control inventory of one complete coded directory.
pub(crate) fn control_inventory(root: &str, id: [u8; 16]) -> Result<Inventory> {
    frame_inventory::inspect_code(
        Path::new(root),
        crate::bench_server::protocol::StoreId(id),
        placement::RANGES as usize,
    )
    .map_err(|error| invalid(&format!("the digest control inventory failed: {error}")))
}

/// Replay the slot assignment independently of the engine.
pub(crate) fn structure(dir: &str, id: [u8; 16], policy: Policy) -> Result<Inventory> {
    frame_inventory::inspect_placed(
        Path::new(dir),
        crate::bench_server::protocol::StoreId(id),
        placement::RANGES as usize,
        policy.label(),
    )
    .map_err(|error| {
        invalid(&format!(
            "the {} placement inventory failed: {error}",
            policy.label()
        ))
    })
}
