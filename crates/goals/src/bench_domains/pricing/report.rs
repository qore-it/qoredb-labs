//! Parse and re-derive the checked four-group control from a `bench-extent` report.
use super::arithmetic::{
    Result, add, field, invalid, items, mul, rate, scale, sets, sum_numbers, text,
};
use qoredb_goals::GoalError;
use serde_json::{Value, json};

pub(super) const RESULT_SCHEMA: &str = "qoredb-goals/coded-media-full-cost/v1";
pub(super) const PROOF: u64 = 408;
pub(super) const UTILIZATION: u64 = 80;
const SCHEMA: &str = "qoredb-goals/bench-extent/v1";
const SIZES_SCHEMA: &str = "qoredb-goals/placement-sizes/v1";
const BUDGET_SCHEMA: &str = "qoredb-goals/pack-budget/v1";
const ROUTE_PREFIX: u64 = 268;
const EXTENT_WRAPPER: u64 = 64;
const MAX_CODED_RANGE: u64 = 8_388_608;
const MIN_RANGES: usize = 2;
const MAX_RANGES: usize = 255;
const MIN_PAYLOAD: u64 = 128;
const MAX_PAYLOAD: u64 = 8192;
const RANGE_TRANSACTIONS: u64 = 6;
const SLOTS: usize = 8;

/// Replay the controlled slot stream and return its wrapper and masks.
fn mask_stream(schedule: &Value, lengths: &[u64]) -> Result<(u64, Vec<u8>)> {
    match schedule.get("mode").and_then(Value::as_str) {
        Some("balanced") => {
            if !schedule.get("plan").is_none_or(Value::is_null) {
                return invalid("balanced control must not carry a plan");
            }
            let mut buckets = [0u64; SLOTS];
            let masks = lengths
                .iter()
                .map(|&n| {
                    let i = (0..SLOTS)
                        .min_by_key(|&i| buckets[i])
                        .expect("eight buckets");
                    buckets[i] += n.div_ceil(2);
                    i as u8 | ((i.count_ones() as u8 & 1) << 3)
                })
                .collect();
            Ok((108, masks))
        }
        Some("online" | "window") => {
            let masks = items(schedule.pointer("/plan/masks"), "placement masks")?;
            if masks.len() != lengths.len() {
                return invalid("one mask per coded range is required");
            }
            let masks = masks
                .iter()
                .map(|value| match value.as_u64() {
                    Some(n @ 0..=15) => Ok(n as u8),
                    _ => invalid("invalid slot mask"),
                })
                .collect::<Result<Vec<_>>>()?;
            Ok((172, masks))
        }
        _ => invalid("unknown control placement"),
    }
}

fn grouped<'a>(runs: Option<&'a Value>, manifest: &str) -> Result<&'a Value> {
    let arms = items(runs, "layout")?;
    let mut candidates = arms.iter().filter(|arm| {
        matches!(
            (
                arm.pointer("/schedule/marker").and_then(Value::as_u64),
                arm.pointer("/metadata/retained_bytes")
                    .and_then(Value::as_u64),
            ),
            (Some(108), Some(172)) | (Some(172), Some(236))
        )
    });
    let arm = candidates
        .next()
        .ok_or_else(|| GoalError::Invalid("missing grouped extent arm".into()))?;
    if arms.len() != 2 || candidates.next().is_some() {
        return invalid("expected one grouped arm against one control");
    }
    let inventory = arm.get("inventory");
    for other in arms {
        let same = other
            .pointer("/inventory/manifest_sha256")
            .and_then(Value::as_str)
            == Some(manifest)
            && other.pointer("/inventory/ranges") == inventory.and_then(|i| i.get("ranges"))
            && other.pointer("/inventory/object_bytes")
                == inventory.and_then(|i| i.get("object_bytes"))
            && other.get("schedule") == arm.get("schedule");
        if !same {
            return invalid("arms disagree on history, ranges or schedule");
        }
    }
    Ok(arm)
}

pub(super) struct Report {
    pub(super) lengths: Vec<u64>,
    pub(super) logical: u64,
    pub(super) history: u64,
    pub(super) repair_seconds: u64,
    pub(super) audit_seconds: u64,
    pub(super) shared_budget: u64,
    pub(super) link_budget: u64,
    pub(super) point_payload_bps: u64,
    pub(super) movement: u64,
    pub(super) scan: u64,
    pub(super) catalog: u64,
    pub(super) visits: u64,
    pub(super) transactions: u64,
    pub(super) manifest: String,
    pub(super) budget: Value,
    pub(super) control: Control,
}

pub(super) struct Control {
    pub(super) shared: u64,
    pub(super) link: u64,
    pub(super) floor: u64,
    pub(super) repair_phase: u64,
    pub(super) return_phase: u64,
    pub(super) audit_replay_phase: u64,
    pub(super) stored: u64,
    pub(super) peak: u64,
    pub(super) group_bytes: u64,
    pub(super) cold: u64,
    pub(super) catalog: u64,
    pub(super) route: u64,
    pub(super) allocated: u64,
    pub(super) point_bps: u64,
    pub(super) repair_sample: u64,
    pub(super) return_sample: u64,
    pub(super) slowest_repair_us: Option<u64>,
    pub(super) restart_us: Option<u64>,
    pub(super) timer_us: u64,
    pub(super) timer_sets: u64,
}

pub(super) struct Geometry {
    pub(super) group_bytes: u64,
    pub(super) largest_piece: u64,
    pub(super) floor_bytes: u64,
}

impl Report {
    pub(super) fn load(raw: &Value) -> Result<Self> {
        if !raw.is_object() {
            return invalid("expected a bench-extent report object");
        }
        let manifest = text(raw.pointer("/comparison/manifest_sha256"), "range manifest")?;
        if text(raw.get("schema"), "report schema")? != SCHEMA {
            return invalid("expected a qoredb-goals/bench-extent/v1 report");
        }
        if text(raw.get("status"), "report status")? != "passed" {
            return invalid("expected a passed bench-extent report");
        }
        if manifest.len() != 64 || !manifest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return invalid("invalid range manifest digest");
        }
        let arm = grouped(raw.get("runs"), manifest)?;
        let schedule = arm
            .get("schedule")
            .ok_or_else(|| GoalError::Invalid("missing grouped schedule".into()))?;
        let lengths = items(schedule.get("lengths"), "range lengths")?
            .iter()
            .map(|value| field(Some(value), "range length"))
            .collect::<Result<Vec<_>>>()?;
        if !(MIN_RANGES..=MAX_RANGES).contains(&lengths.len()) {
            return invalid("expected a 2..=255 range inventory");
        }
        if lengths.iter().any(|&n| n == 0 || n > MAX_CODED_RANGE) {
            return invalid("invalid coded range length");
        }
        let (wrapper, masks) = mask_stream(schedule, &lengths)?;
        let sizes = raw
            .get("sizes")
            .ok_or_else(|| GoalError::Invalid("missing expected sizes".into()))?;
        if text(sizes.get("schema"), "sizes schema")? != SIZES_SCHEMA {
            return invalid("unknown placement sizes schema");
        }
        let payloads = items(sizes.get("payload_bytes"), "payload sizes")?;
        if payloads.len() != lengths.len()
            || payloads
                .iter()
                .any(|value| !matches!(value.as_u64(), Some(n) if (MIN_PAYLOAD..=MAX_PAYLOAD).contains(&n)))
        {
            return invalid("invalid expected payload sizes");
        }
        let logical = mul(
            RANGE_TRANSACTIONS,
            sum_numbers(payloads, "logical bytes")?,
            "logical bytes",
        )?;
        let ranges = field(arm.pointer("/inventory/ranges"), "range count")?;
        let transactions = field(arm.pointer("/inventory/transactions"), "transaction count")?;
        let allocated = field(arm.pointer("/inventory/allocated_bytes"), "allocated bytes")?;
        if field(arm.pointer("/inventory/object_bytes"), "object bytes")?
            != add(&lengths, "object bytes")?
            || field(
                raw.pointer("/comparison/logical_bytes"),
                "comparison logical bytes",
            )? != logical
            || ranges != lengths.len() as u64
        {
            return invalid("range inventory or logical bytes disagree with the report");
        }
        if transactions == 0 || allocated == 0 {
            return invalid("expected a measured transaction and allocation count");
        }
        let budget = raw
            .pointer("/budget/values")
            .ok_or_else(|| GoalError::Invalid("missing budget values".into()))?;
        if text(budget.get("schema"), "budget schema")? != BUDGET_SCHEMA {
            return invalid("unknown packing budget schema");
        }
        let history = field(budget.get("history_bytes"), "history bytes")?;
        let repair_seconds = field(budget.get("repair_seconds"), "repair seconds")?;
        let audit_seconds = field(budget.get("audit_seconds"), "audit seconds")?;
        let shared_budget = field(budget.get("shared_bps"), "shared budget")?;
        let link_budget = field(budget.get("link_bps"), "link budget")?;
        let point_payload_bps = field(budget.get("point_payload_bps"), "point payload rate")?;
        if history == 0
            || repair_seconds == 0
            || shared_budget == 0
            || link_budget == 0
            || point_payload_bps == 0
            || audit_seconds <= repair_seconds
        {
            return invalid("positive budgets and a handback window are required");
        }
        let movement = field(arm.pointer("/assessment/movement_bps"), "movement rate")?;
        let scan = field(arm.pointer("/assessment/scan_bps"), "scan rate")?;
        let point_bps = field(arm.pointer("/assessment/point_bps"), "point rate")?;
        let peak = field(arm.pointer("/row/peak_link_bytes"), "peak link bytes")?;
        let stored = field(arm.pointer("/row/coded_bytes"), "coded bytes")?;
        let replay = field(
            arm.pointer("/metadata/audit_replay_bytes"),
            "audit replay bytes",
        )?;
        let policies = items(
            raw.pointer("/comparison/extents/policies"),
            "extent policies",
        )?;
        let mut serial = policies
            .iter()
            .filter(|policy| policy.get("label").and_then(Value::as_str) == Some("extent"));
        let policy = serial
            .next()
            .ok_or_else(|| GoalError::Invalid("missing serial grouped policy".into()))?;
        if serial.next().is_some() || policy.get("grouped") != Some(&Value::Bool(true)) {
            return invalid("expected exactly one grouped extent policy");
        }
        let turns = field(policy.get("turns"), "turn count")?;
        if !(1..=ranges).contains(&turns) {
            return invalid("invalid turn count");
        }
        if schedule.get("marker") != Some(&json!(wrapper))
            || arm
                .pointer("/metadata/retained_bytes")
                .and_then(Value::as_u64)
                != Some(wrapper + EXTENT_WRAPPER)
        {
            return invalid("grouped marker does not match the checked wrapper");
        }
        let mut links = vec![vec![0u64; SLOTS]; SLOTS];
        let mut group_bytes = 0u64;
        let mut largest = 0u64;
        for (&length, &mask) in lengths.iter().zip(&masks) {
            let piece = length.div_ceil(2);
            group_bytes = add(&[group_bytes, piece], "group bytes")?;
            largest = largest.max(piece);
            let slots: Vec<usize> = (0..4)
                .map(|i| 2 * i + usize::from((mask >> i) & 1))
                .collect();
            for &src in &slots {
                for &dst in &slots {
                    if src != dst {
                        links[src][dst] = add(&[links[src][dst], piece], "link bytes")?;
                    }
                }
            }
        }
        if schedule.pointer("/loads/links") != Some(&json!(links)) {
            return invalid("grouped link matrix does not match the recorded plan");
        }
        let peak_model = links.iter().flatten().copied().max().unwrap_or(0);
        if peak_model != peak || mul(4, group_bytes, "coded bytes")? != stored {
            return invalid("peak or coded bytes disagree with the measured control");
        }
        let route = add(&[ROUTE_PREFIX, wrapper, EXTENT_WRAPPER], "route bytes")?;
        let first = lengths[0].div_ceil(2);
        let last = lengths[lengths.len() - 1].div_ceil(2);
        let cold = add(
            &[
                mul(2, add(&[first, last], "cold fragments")?, "cold fragments")?,
                mul(16, route, "cold routes")?,
                mul(4, PROOF, "cold proofs")?,
            ],
            "cold open",
        )?;
        let catalog = add(
            &[
                mul(PROOF, ranges, "catalog proofs")?,
                mul(57, turns, "catalog headers")?,
                mul(2, route, "catalog routes")?,
            ],
            "catalog",
        )?;
        let repair_sample = add(
            &[mul(4, group_bytes, "repair sample")?, cold, catalog],
            "repair sample",
        )?;
        let return_sample = add(
            &[mul(2, group_bytes, "return sample")?, catalog],
            "return sample",
        )?;
        let repair_phase = rate(repair_sample, history, logical, repair_seconds)?;
        let return_phase = rate(
            return_sample,
            history,
            logical,
            audit_seconds - repair_seconds,
        )?;
        let audit_replay_phase = rate(replay, history, logical, audit_seconds)?;
        let link = rate(peak, history, logical, repair_seconds)?;
        let floor = rate(
            largest.max(group_bytes.div_ceil(4)),
            history,
            logical,
            repair_seconds,
        )?;
        let shared = add(
            &[
                movement,
                scan,
                point_bps,
                audit_replay_phase,
                repair_phase.max(return_phase),
            ],
            "rescheduled shared rate",
        )?;
        let passes = items(arm.get("passes"), "point passes")?;
        let pass = passes
            .first()
            .ok_or_else(|| GoalError::Invalid("missing point pass".into()))?;
        let read = field(pass.get("read_bytes"), "pass read bytes")?;
        let proof_touch = field(pass.get("proof_touch_bytes"), "pass proof bytes")?;
        let shard_reads = field(pass.pointer("/counters/shard_reads"), "shard reads")?;
        if field(pass.pointer("/counters/shards"), "shard count")? != 4
            || shard_reads < mul(2, transactions, "shard reads")?
            || shard_reads % 2 != 0
            || proof_touch != mul(PROOF, transactions, "point proofs")?
        {
            return invalid("point pass does not hold the four-group shard and proof charges");
        }
        if read == 0
            || passes.iter().any(|other| {
                other.get("read_bytes").and_then(Value::as_u64) != Some(read)
                    || other.get("proof_touch_bytes").and_then(Value::as_u64) != Some(proof_touch)
            })
        {
            return invalid("paired point passes disagree on read or proof bytes");
        }
        let visits = mul(transactions, wrapper + EXTENT_WRAPPER, "marker visits")?;
        if scale(
            add(&[read, proof_touch, visits], "point volume")?,
            point_payload_bps,
            logical,
            "point rate",
        )? != point_bps
        {
            return invalid("recorded point rate disagrees with the measured pass");
        }
        let cost = policy
            .get("cost")
            .ok_or_else(|| GoalError::Invalid("missing recorded policy cost".into()))?;
        if field(cost.get("link_bps"), "recorded link rate")? != link
            || field(cost.get("cold_open_bytes"), "recorded cold open")? != cold
            || field(cost.get("catalog_bytes_per_sweep"), "recorded catalog")? != catalog
            || field(cost.get("logical_bytes"), "recorded logical bytes")? != logical
            || field(cost.get("history_bytes"), "recorded history bytes")? != history
            || field(
                cost.get("rescheduled_shared_bps"),
                "recorded rescheduled rate",
            )? != shared
            || field(cost.get("repair_sample_bytes"), "recorded repair sample")? != repair_sample
            || field(cost.get("return_sample_bytes"), "recorded return sample")? != return_sample
            || field(cost.get("utilization_percent"), "recorded utilization")? != UTILIZATION
            || field(
                arm.pointer("/row/required_link_bps"),
                "recorded required link",
            )? != link
        {
            return invalid("could not reproduce the measured four-group control");
        }
        let timer_us = field(cost.get("timer_us_per_repeated_sample"), "timer pause")?;
        let timer_sets = field(cost.get("timer_only_sets"), "timer floor")?;
        if timer_us == 0 || sets(history, logical, repair_seconds, timer_us)? != timer_sets {
            return invalid("recorded timer floor disagrees with the checked worker capacity");
        }
        Ok(Self {
            lengths,
            logical,
            history,
            repair_seconds,
            audit_seconds,
            shared_budget,
            link_budget,
            point_payload_bps,
            movement,
            scan,
            catalog,
            visits,
            transactions,
            manifest: manifest.to_owned(),
            budget: budget.clone(),
            control: Control {
                shared,
                link,
                floor,
                repair_phase,
                return_phase,
                audit_replay_phase,
                stored,
                peak,
                group_bytes,
                cold,
                catalog,
                route,
                allocated,
                point_bps,
                repair_sample,
                return_sample,
                slowest_repair_us: cost.get("slowest_repair_busy_us").and_then(Value::as_u64),
                restart_us: arm.pointer("/row/restart_us").and_then(Value::as_u64),
                timer_us,
                timer_sets,
            },
        })
    }

    /// `H = sum(ceil(length / k))` and the checked even-split lower bound.
    pub(super) fn geometry(&self, required: u64) -> Result<Geometry> {
        if required == 0 {
            return invalid("required group count must be positive");
        }
        let mut group_bytes = 0u64;
        let mut largest = 0u64;
        for &length in &self.lengths {
            let piece = length.div_ceil(required);
            group_bytes = add(&[group_bytes, piece], "modelled group bytes")?;
            largest = largest.max(piece);
        }
        Ok(Geometry {
            group_bytes,
            largest_piece: largest,
            floor_bytes: largest.max(group_bytes.div_ceil(4)),
        })
    }
}
