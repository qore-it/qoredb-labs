//! Read and re-check the replayed renewal arm this budget extends.
use super::arithmetic::{Res, add, field, mul, require, sub, text};
use qoredb_goals::GoalError;
use serde_json::Value;

pub(super) const PRICE_SCHEMA: &str = "qoredb-goals/renewal-restart-price/v1";
pub(super) const BUDGET_SCHEMA: &str = "qoredb-goals/pack-budget/v1";
pub(super) const GROUPS: u64 = 4;
pub(super) const REQUIRED: u64 = 2;
pub(super) const RESERVE_NUM: u64 = 4;
pub(super) const RESERVE_DEN: u64 = 5;

pub(super) struct Samples {
    pub(super) normal: u64,
    pub(super) verified: u64,
    pub(super) terminal: u64,
}

/// Every measured value the 4/2 price reuses, with the shape of a replayed arm.
pub(super) struct Arm {
    pub(super) group_bytes: u64,
    pub(super) logical: u64,
    pub(super) history: u64,
    pub(super) repair_seconds: u64,
    pub(super) shared_budget: u64,
    pub(super) link_budget: u64,
    pub(super) point_rate: u64,
    pub(super) growth: u64,
    pub(super) foreground: u64,
    pub(super) link_bps: u64,
    pub(super) samples: Samples,
    pub(super) target_prefix: u64,
    pub(super) first_record: u64,
    pub(super) record_walk: u64,
    pub(super) handback: u64,
    pub(super) audit: u64,
    pub(super) enrollment: u64,
    pub(super) control_body: u64,
    pub(super) control_bind: u64,
    pub(super) sweep: u64,
    pub(super) control_return: u64,
    pub(super) control_audit: u64,
    pub(super) ordinary_recorded: Option<u64>,
    pub(super) nonpoint: u64,
}

/// The first of several layouts that carries this scalar.
fn first(raw: &Value, paths: &[&str], what: &str) -> Res<u64> {
    paths
        .iter()
        .find_map(|path| raw.pointer(path).and_then(Value::as_u64))
        .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
}

fn object<'a>(value: &'a Value, key: &str, what: &str) -> Res<&'a Value> {
    value
        .get(key)
        .ok_or_else(|| GoalError::Invalid(format!("missing {what}")))
}

impl Arm {
    pub(super) fn load(raw: &Value) -> Res<Self> {
        require(raw.is_object(), "expected one replayed renewal arm")?;
        let pricing = object(raw, "pricing", "arm price")?;
        require(
            text(pricing.get("schema"), "arm price schema")? == PRICE_SCHEMA,
            "expected a qoredb-goals/renewal-restart-price/v1 arm price",
        )?;
        require(
            pricing.get("planning_only") == Some(&Value::Bool(true)),
            "the replayed arm must stay planning only",
        )?;
        require(
            pricing.get("qualification_evidence") == Some(&Value::Bool(false)),
            "the replayed arm cannot carry qualification evidence",
        )?;
        let scalar = |key: &str, what: &str| -> Res<u64> {
            raw.get(key)
                .and_then(Value::as_u64)
                .or_else(|| pricing.get(key).and_then(Value::as_u64))
                .ok_or_else(|| GoalError::Invalid(format!("missing or invalid {what}")))
        };
        require(
            scalar("groups", "arm group count")? == GROUPS,
            "this budget prices the four-group layout only",
        )?;
        require(
            scalar("required", "required group count")? == REQUIRED,
            "this budget prices the 4/2 layout only",
        )?;
        require(
            scalar("slots", "slot count")? == 2 * GROUPS,
            "a 4/2 layout assigns eight slots",
        )?;

        let budget = object(pricing, "budget", "arm budget")?;
        require(
            text(budget.get("schema"), "budget schema")? == BUDGET_SCHEMA,
            "unknown packing budget schema",
        )?;
        let history = field(budget.get("history_bytes"), "history bytes")?;
        let repair_seconds = field(budget.get("repair_seconds"), "repair seconds")?;
        let audit_seconds = field(budget.get("audit_seconds"), "audit seconds")?;
        let shared_budget = field(budget.get("shared_bps"), "shared budget")?;
        let link_budget = field(budget.get("link_bps"), "link budget")?;
        let point_rate = field(budget.get("point_payload_bps"), "point rate")?;
        let growth = field(budget.get("growth_payload_bps"), "growth rate")?;
        require(history > 0, "positive history bytes are required")?;
        require(
            repair_seconds > 0 && audit_seconds > repair_seconds,
            "positive windows and a later handback window are required",
        )?;
        require(
            shared_budget > 0 && link_budget > 0 && point_rate > 0 && growth > 0,
            "positive channel, point and growth budgets are required",
        )?;

        let control = object(pricing, "control", "control price")?;
        let group_bytes = first(
            pricing,
            &["/geometry/group_bytes", "/control/group_bytes"],
            "coded group bytes",
        )?;
        let ranges = first(
            pricing,
            &["/geometry/ranges", "/evidence/arm/ranges"],
            "range count",
        )?;
        let logical = first(
            pricing,
            &["/geometry/logical_bytes", "/evidence/arm/logical_bytes"],
            "logical bytes",
        )?;
        let movement = first(
            pricing,
            &["/repair/movement_bps", "/evidence/arm/movement_bps"],
            "movement rate",
        )?;
        let scan = first(
            pricing,
            &["/repair/scan_bps", "/evidence/arm/scan_bps"],
            "scan rate",
        )?;
        let coded = field(control.get("coded_bytes"), "coded bytes")?;
        require(
            group_bytes > 0 && mul(GROUPS, group_bytes, "coded body")? == coded,
            "coded bytes are not the four-group body",
        )?;
        require(
            ranges > 0 && logical > 0,
            "positive ranges and logical bytes are required",
        )?;

        let point = object(pricing, "point", "point price")?;
        let point_shard = field(point.get("shard_bytes"), "point shard bytes")?;
        let point_proof = field(point.get("proof_bytes"), "point proof bytes")?;
        let point_visit = field(point.get("visit_bytes"), "point visit bytes")?;
        let point_total = field(point.get("total_bytes"), "point total bytes")?;
        let point_bps = field(point.get("bps"), "point rate")?;
        let foreground = field(point.get("foreground_bps"), "foreground rate")?;
        require(
            point_shard > 0 && point_proof > 0 && point_visit > 0,
            "the point pass must read shard, proof and visit bytes",
        )?;
        require(
            add(&[point_shard, point_proof, point_visit], "point volume")? == point_total,
            "the point pass is not its shard, proof and visit bytes",
        )?;
        require(
            add(&[movement, scan, point_bps], "foreground rate")? == foreground,
            "the foreground rate is not movement, scan and point",
        )?;

        let plans = object(pricing, "plans", "plans")?;
        let samples = Samples {
            normal: field(plans.pointer("/normal/sample_bytes"), "normal sample bytes")?,
            verified: field(
                plans.pointer("/verified_restart/sample_bytes"),
                "verified restart sample bytes",
            )?,
            terminal: field(
                plans.pointer("/terminal_recheck/sample_bytes"),
                "terminal recheck sample bytes",
            )?,
        };
        require(
            samples.normal > 0
                && samples.normal <= samples.verified
                && samples.verified <= samples.terminal,
            "the renewal schedules are not ordered",
        )?;
        let link_bps = field(
            plans.pointer("/verified_restart/link_bps"),
            "verified direct link rate",
        )?;
        require(
            link_bps > 0 && link_bps == field(pricing.get("link_bps"), "arm link rate")?,
            "the verified and arm direct link rates disagree",
        )?;

        let validation = object(pricing, "validation", "validation price")?;
        let target_prefix = field(validation.get("target_prefix_bytes"), "target prefix")?;
        let first_record = field(validation.get("first_record_bytes"), "prefix proof bytes")?;
        let handback = field(validation.get("handback_return_bps"), "handback rate")?;
        let audit = field(validation.get("independent_audit_bps"), "audit rate")?;
        let record_walk = first(
            pricing,
            &[
                "/evidence/arm/record_walk_bytes",
                "/charges/record_walk_removed_bytes",
            ],
            "whole record walk",
        )?;
        require(
            target_prefix > 0 && target_prefix <= group_bytes,
            "the target prefix is outside one group",
        )?;
        require(
            first_record > 0 && first_record <= record_walk && record_walk > 0,
            "the prefix proof walk is outside the whole record walk",
        )?;
        require(
            handback > 0 && audit > 0,
            "positive handback and audit rates are required",
        )?;

        let retained = object(pricing, "retained", "retained price")?;
        let enrollment = field(
            retained.get("enrollment_at_growth_bps"),
            "enrollment at growth",
        )?;
        require(enrollment > 0, "enrollment must be charged concurrently")?;

        let charges = object(pricing, "charges", "charges")?;
        let control_body = field(charges.get("control_body_bytes"), "control body")?;
        let control_bind = field(charges.get("control_bind_bytes"), "control bind")?;
        let sweep = field(charges.get("sweep_overhead_bytes"), "sweep header")?;
        let control_route = field(control.get("route_bytes"), "control route")?;
        let catalog = field(control.get("catalog_bytes_per_sweep"), "control catalog")?;
        require(
            add(&[coded, catalog], "control body")? == control_body,
            "the ordinary body is not the coded body plus its catalog",
        )?;
        require(
            add(
                &[57, mul(2, control_route, "repeated marker")?],
                "sweep header",
            )? == sweep,
            "the repeated header is not 57 plus two markers",
        )?;
        require(
            control_bind > 0
                && control_bind == field(control.get("cold_open_bytes"), "control open")?,
            "the ordinary binds disagree",
        )?;

        if let Some(recorded) = pricing
            .pointer("/evidence/arm/history_bytes")
            .and_then(Value::as_u64)
        {
            require(
                recorded == history,
                "the arm history and budget history disagree",
            )?;
        }

        Ok(Self {
            group_bytes,
            logical,
            history,
            repair_seconds,
            shared_budget,
            link_budget,
            point_rate,
            growth,
            foreground,
            link_bps,
            samples,
            target_prefix,
            first_record,
            record_walk,
            handback,
            audit,
            enrollment,
            control_body,
            control_bind,
            sweep,
            control_return: field(control.get("return_phase_bps"), "control return phase")?,
            control_audit: field(
                control.get("audit_replay_phase_bps"),
                "control audit replay",
            )?,
            ordinary_recorded: pricing
                .pointer("/ordinary_targeted/sample_bytes")
                .and_then(Value::as_u64),
            nonpoint: add(&[movement, scan], "movement and scan")?,
        })
    }

    /// The whole target prefix a terminal schedule rechecks.
    pub(super) fn full_prefix(&self) -> u64 {
        self.group_bytes
    }

    /// The first extent's target prefix an interrupted continuation rechecks.
    pub(super) fn short_prefix(&self) -> u64 {
        self.target_prefix
    }

    /// Substitute one schedule's charged target bytes with the wire that replaces them.
    pub(super) fn replace(&self, old: u64, charged: u64, wire: u64, what: &str) -> Res<u64> {
        add(&[sub(old, charged, what)?, wire], what)
    }
}
