//! Re-derive the measured denominators a lane price may charge.
use super::super::super::pricing::arithmetic::{Res, add, field, mul, rate, require, text};
use qoredb_goals::GoalError;
use serde_json::Value;

const PRICE_SCHEMA: &str = "qoredb-goals/renewal-restart-price/v1";
const BUDGET_SCHEMA: &str = "qoredb-goals/pack-budget/v1";

/// The exact stronger D039 full-site terminal control recorded in the arm.
pub(super) struct Terminal {
    pub shared: u64,
    pub link: u64,
    pub phase: u64,
    pub sample: u64,
    pub link_bytes: u64,
    pub fits_1x: bool,
    pub fits_150: bool,
    pub fits_slow_link: bool,
    pub fits_equal_cost: bool,
}

/// One replayed four-group arm, split into the values a lane bill needs.
pub(super) struct Prior {
    pub history: u64,
    pub logical: u64,
    pub repair_seconds: u64,
    pub audit_seconds: u64,
    pub shared_budget: u64,
    pub link_budget: u64,
    pub group_bytes: u64,
    pub movement: u64,
    pub scan: u64,
    pub point: u64,
    pub enrollment: u64,
    pub audit_replay: u64,
    pub handback: u64,
    pub catalog: u64,
    pub cold_open: u64,
    pub route: u64,
    pub witness: u64,
    pub growth: u64,
    pub allocation_delta: i64,
    pub retained_total: u64,
    pub manifest: String,
    pub terminal: Terminal,
}

pub(super) fn load(raw: &Value) -> Res<Prior> {
    require(raw.is_object(), "expected one bench-renew four-group arm")?;
    let p = raw
        .get("pricing")
        .ok_or_else(|| GoalError::Invalid("missing arm pricing".into()))?;
    require(
        text(p.get("schema"), "arm price schema")? == PRICE_SCHEMA,
        "expected a qoredb-goals/renewal-restart-price/v1 arm price",
    )?;
    require(
        p.get("planning_only") == Some(&Value::Bool(true)),
        "the arm price must stay planning only",
    )?;
    require(
        field(p.get("groups"), "priced group count")? == 4,
        "an interleaved price starts from the four-group control",
    )?;
    require(
        field(p.get("required"), "required pieces")? == 2,
        "a 4/2 code requires exactly two pieces",
    )?;
    require(
        field(p.get("slots"), "slot count")? == 8,
        "four groups assign eight slots",
    )?;

    let budget = p
        .get("budget")
        .ok_or_else(|| GoalError::Invalid("missing arm budget".into()))?;
    require(
        text(budget.get("schema"), "budget schema")? == BUDGET_SCHEMA,
        "unknown packing budget schema",
    )?;
    let history = field(budget.get("history_bytes"), "history bytes")?;
    require(
        history >= super::HISTORY_FLOOR,
        "the full 2 PB retained logical denominator is required",
    )?;
    let repair_seconds = field(budget.get("repair_seconds"), "repair seconds")?;
    let audit_seconds = field(budget.get("audit_seconds"), "audit seconds")?;
    let shared_budget = field(budget.get("shared_bps"), "shared provision")?;
    let link_budget = field(budget.get("link_bps"), "link provision")?;
    let growth = field(budget.get("growth_payload_bps"), "growth payload rate")?;
    require(
        repair_seconds > 0 && audit_seconds > repair_seconds,
        "a positive repair window and a longer handback window are required",
    )?;
    require(
        shared_budget > 0 && link_budget > 0 && growth > 0,
        "positive channel and growth provisions are required",
    )?;

    let basis = &p["evidence"]["arm"];
    let group_bytes = field(basis.get("group_bytes"), "group bytes")?;
    let logical = field(basis.get("logical_bytes"), "logical bytes")?;
    let movement = field(basis.get("movement_bps"), "movement rate")?;
    let scan = field(basis.get("scan_bps"), "scan rate")?;
    require(
        group_bytes > 0 && logical > 0 && movement > 0 && scan > 0,
        "positive group, logical, movement and scan values are required",
    )?;

    let control = p
        .get("control")
        .ok_or_else(|| GoalError::Invalid("missing arm control".into()))?;
    let audit_replay = field(control.get("audit_replay_phase_bps"), "audit replay phase")?;
    let catalog = field(
        control.get("catalog_bytes_per_sweep"),
        "catalog bytes per sweep",
    )?;
    let cold_open = add(
        &[field(p.pointer("/charges/bind_bytes"), "indexed bind")?, 37],
        "cell bind",
    )?;
    require(
        audit_replay > 0 && catalog > 0 && cold_open > 37,
        "positive audit, handback, catalog and cold-open charges are required",
    )?;

    let retained = p
        .get("retained")
        .ok_or_else(|| GoalError::Invalid("missing retained metadata".into()))?;
    let route = field(retained.get("route_bytes"), "route bytes")?;
    let witness = field(retained.get("witness_bytes"), "witness bytes")?;
    let enrollment = field(
        retained.get("enrollment_at_growth_bps"),
        "enrollment at growth",
    )?;
    let allocation_delta = retained["allocated_delta_bytes"]
        .as_i64()
        .ok_or_else(|| GoalError::Invalid("missing allocation delta".into()))?;
    let handback = rate(
        add(
            &[
                mul(2, group_bytes, "target and helper")?,
                catalog,
                cold_open,
                route,
            ],
            "cell handback",
        )?,
        history,
        logical,
        audit_seconds - repair_seconds,
    )?;
    let retained_total = field(retained.get("total_bytes"), "retained total")?;
    require(
        route > 0 && witness > 0 && enrollment > 0 && retained_total > 0,
        "positive route, witness, enrollment and retained totals are required",
    )?;

    let point = field(p.pointer("/point/bps"), "point rate")?;
    require(point > 0, "a positive point rate is required")?;
    let manifest = text(p.get("manifest_sha256"), "range manifest")?.to_owned();
    require(
        manifest.len() == 64 && manifest.bytes().all(|b| b.is_ascii_hexdigit()),
        "invalid range manifest digest",
    )?;

    let t = p
        .pointer("/plans/terminal_recheck")
        .ok_or_else(|| GoalError::Invalid("missing D039 terminal control".into()))?;
    let terminal = Terminal {
        shared: field(t.get("shared_bps"), "terminal shared rate")?,
        link: field(t.get("link_bps"), "terminal link rate")?,
        phase: field(t.get("phase_bps"), "terminal phase rate")?,
        sample: field(t.get("sample_bytes"), "terminal sample")?,
        link_bytes: field(t.get("link_bytes"), "terminal link bytes")?,
        fits_1x: flag(t.get("fits_with_headroom"), "terminal headroom")?,
        fits_150: flag(t.get("fits_at_150_percent"), "terminal 1.5x")?,
        fits_slow_link: flag(t.get("fits_slow_link"), "terminal slow link")?,
        fits_equal_cost: flag(t.get("fits_at_equal_cost"), "terminal equal cost")?,
    };
    require(
        terminal.shared > 0 && terminal.link > 0 && terminal.sample > 0,
        "the D039 terminal control must carry a positive price",
    )?;

    Ok(Prior {
        history,
        logical,
        repair_seconds,
        audit_seconds,
        shared_budget,
        link_budget,
        group_bytes,
        movement,
        scan,
        point,
        enrollment,
        audit_replay,
        handback,
        catalog,
        cold_open,
        route,
        witness,
        growth,
        allocation_delta,
        retained_total,
        manifest,
        terminal,
    })
}

fn flag(value: Option<&Value>, what: &str) -> Res<bool> {
    value
        .and_then(Value::as_bool)
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}
