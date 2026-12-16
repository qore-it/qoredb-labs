//! An unclean kill, a rebind and the strict disabled control keep the plan.
use super::super::super::{Result, Run, ensure, history::write};
use super::decision::Decision;
use super::fixture::{self, Fixture};
use crate::bench_server::protocol::{FRAME_PACKING_OFF, FRAME_PACKING_PLANNED, TIER_READ_FRAME};
use crate::check_store::packing_plan::{HEAD, Mode, THROUGH};
use serde_json::{Value, json};

pub(super) struct Recovery {
    pub plan: crate::check_store::packing_plan::Plan,
    pub layout: bool,
    pub audit: Value,
    pub disabled: crate::check_store::packing_plan::Plan,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture, planned: &Decision) -> Result<Recovery> {
    let recovered = run
        .cmd(vec![
            "recover".into(),
            f.planned.clone(),
            "--tier-dir".into(),
            f.dirs[3].clone(),
        ])?
        .0;
    let info = &recovered["info"];
    ensure(
        info["head"] == HEAD
            && info["store_id"] == json!(f.store)
            && info["events"] == HEAD
            && info["logical_payload_bytes"] == 3600 * HEAD,
        "recovery lost an acknowledged version or changed its charges",
    )?;
    let server = fixture::host(
        run,
        &f.planned,
        f.store,
        Some(&f.dirs[3]),
        FRAME_PACKING_PLANNED,
        Some(TIER_READ_FRAME),
        "plan-recovered.log",
    )?;
    let mut peer = server.connect()?;
    let plan = fixture::plan(&mut peer, f.store)?;
    ensure(
        plan.mode == Mode::Planned
            && plan.head == HEAD
            && plan.through == THROUGH
            && plan.transactions == 0,
        "the recovered plan changed its sealed decision",
    )?;
    let status = fixture::status(&mut peer)?;
    let layout = status.packed_layout
        && status.mode == FRAME_PACKING_PLANNED
        && status.through == THROUGH
        && status.store_id == f.store
        && status.head == HEAD
        && status.transactions == 0;
    ensure(layout, "the recovered store lost its packed layout")?;
    planned.answers.compare(&mut peer, "the recovered plan")?;
    for n in 1..=HEAD {
        write(
            &mut peer,
            f.store,
            &format!("packingplan/{n}"),
            fixture::ENTITY,
            700 + n as i64,
            &f.texts[n as usize - 1],
            n,
        )?;
    }
    ensure(
        fixture::plan(&mut peer, f.store)? == plan,
        "retries changed the recovered plan",
    )?;
    server.finish(run)?;

    let audit = run
        .cmd(vec![
            "audit".into(),
            f.planned.clone(),
            "--rows=256".into(),
            "--tier-dir".into(),
            f.dirs[3].clone(),
        ])?
        .0;
    ensure(
        audit["transactions"] == serde_json::json!(fixture::HEAD)
            && audit["events"] == serde_json::json!(fixture::HEAD)
            && audit.get("next") == Some(&Value::Null),
        "the recovered plan did not audit the whole history",
    )?;

    let plain = fixture::host(
        run,
        &f.planned,
        f.store,
        Some(&f.dirs[3]),
        FRAME_PACKING_OFF,
        Some(TIER_READ_FRAME),
        "plan-off.log",
    )?;
    ensure(
        plain.ready().frame_packing.as_deref() == Some(FRAME_PACKING_OFF),
        "the disabled policy was not echoed",
    )?;
    let mut peer = plain.connect()?;
    let disabled = fixture::plan(&mut peer, f.store)?;
    disabled.disabled()?;
    let status = fixture::status(&mut peer)?;
    ensure(
        status.mode == FRAME_PACKING_OFF
            && status.packed_layout
            && status.through == THROUGH
            && status.store_id == f.store
            && status.head == HEAD,
        "disabled rebind lost packed history",
    )?;
    planned.answers.compare(&mut peer, "the disabled rebind")?;
    plain.finish(run)?;
    ensure(
        fixture::lengths(&fixture::inspect(&f.dirs[3], f.store)?)? == planned.lengths,
        "recovery or disabled rebind changed the stored frames",
    )?;
    Ok(Recovery {
        plan,
        layout,
        audit,
        disabled,
    })
}
