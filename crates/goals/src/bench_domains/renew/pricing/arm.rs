//! Re-derive one measured `bench-domains` arm before it can price a renewal.
mod price;

use super::arithmetic::{Res, add, field, mul, require, scale, sub, text};
use serde_json::Value;

/// One verified per-range proof record.
pub(super) const PROOF: u64 = 408;
/// Marker visits the established control charges on every open.
pub(super) const MARKER_VISITS: u64 = 16;
/// Boundary-proof visits the established control charges on every open.
pub(super) const PROOF_VISITS: u64 = 4;
/// The checked control is always the established four-group rescheduled arm.
pub(super) const CONTROL_GROUPS: u64 = 4;
pub(super) const CONTROL_REQUIRED: u64 = 2;
pub(super) const CONTROL_SOURCE: &str = "bench-extent-rescheduled";
const PRICE_SCHEMA: &str = "qoredb-goals/coded-media-full-cost/v1";
const BUDGET_SCHEMA: &str = "qoredb-goals/pack-budget/v1";
const MIN_GROUPS: u64 = 4;
const MAX_GROUPS: u64 = 6;

pub(super) struct Point {
    pub(super) shard: u64,
    pub(super) proof: u64,
    pub(super) visit: u64,
    pub(super) total: u64,
    pub(super) bps: u64,
    pub(super) records: u64,
    pub(super) reads: u64,
}

pub(super) struct Repair {
    pub(super) cold_open: u64,
    pub(super) cold_record: u64,
    pub(super) sample: u64,
    pub(super) return_sample: u64,
    pub(super) phase: u64,
    pub(super) return_phase: u64,
    pub(super) audit_replay: u64,
    pub(super) foreground: u64,
}

pub(super) struct Control {
    pub(super) shared: u64,
    pub(super) link: u64,
    pub(super) cold: u64,
    pub(super) catalog: u64,
    pub(super) route: u64,
    pub(super) peak: u64,
    pub(super) group_bytes: u64,
    pub(super) stored: u64,
    pub(super) sample: u64,
    pub(super) return_sample: u64,
    pub(super) point_bps: u64,
    pub(super) phase: u64,
    pub(super) return_phase: u64,
    pub(super) audit_replay: u64,
    pub(super) slowest_repair_us: Option<u64>,
    pub(super) restart_us: Option<u64>,
}

pub(super) struct Restart {
    pub(super) extra_bytes: u64,
    pub(super) first_us: u64,
    pub(super) first_missing: u64,
    pub(super) complete_first_page: bool,
    pub(super) from_zero_us: Option<u64>,
    pub(super) resumed_us: Option<u64>,
}

pub(super) struct Recorded {
    pub(super) shared: u64,
    pub(super) link: u64,
    pub(super) interrupted_shared: Option<u64>,
}

/// Denominators and measured media every arm charge is re-derived against.
pub(super) struct Basis {
    pub(super) groups: u64,
    pub(super) required: u64,
    pub(super) history: u64,
    pub(super) logical: u64,
    pub(super) repair_seconds: u64,
    pub(super) audit_seconds: u64,
    pub(super) stored: u64,
    pub(super) group_bytes: u64,
    pub(super) peak: u64,
    pub(super) movement: u64,
    pub(super) scan: u64,
    pub(super) point_bps: u64,
}

pub(super) struct Arm {
    pub(super) groups: u64,
    pub(super) required: u64,
    pub(super) slots: u64,
    pub(super) ranges: u64,
    pub(super) logical: u64,
    pub(super) history: u64,
    pub(super) repair_seconds: u64,
    pub(super) audit_seconds: u64,
    pub(super) shared_budget: u64,
    pub(super) link_budget: u64,
    pub(super) point_rate: u64,
    pub(super) movement: u64,
    pub(super) scan: u64,
    pub(super) point: Point,
    pub(super) stored: u64,
    pub(super) group_bytes: u64,
    pub(super) peak: u64,
    pub(super) largest_piece: u64,
    pub(super) repair: Repair,
    pub(super) control: Control,
    pub(super) restart: Restart,
    pub(super) recorded: Recorded,
    pub(super) manifest: String,
    pub(super) budget: Value,
}

impl Arm {
    pub(super) fn load(raw: &Value) -> Res<Self> {
        require(raw.is_object(), "expected one bench-domains run arm")?;
        let pricing = raw
            .get("pricing")
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing arm pricing".into()))?;
        require(
            text(pricing.get("schema"), "arm price schema")? == PRICE_SCHEMA,
            "expected a qoredb-goals/coded-media-full-cost/v1 arm price",
        )?;
        require(
            pricing.get("planning_only") == Some(&Value::Bool(true)),
            "the arm price must stay planning only",
        )?;
        let groups = field(raw.get("groups"), "arm group count")?;
        require(
            (MIN_GROUPS..=MAX_GROUPS).contains(&groups),
            "matched coded media are 4/2, 5/3 and 6/4 only",
        )?;
        require(
            field(pricing.get("groups"), "priced group count")? == groups,
            "arm and price disagree on the group count",
        )?;
        let required = field(pricing.get("required"), "required group count")?;
        require(
            required == groups - 2,
            "a matched code needs two fewer required groups",
        )?;
        require(
            field(pricing.get("slots"), "slot count")? == 2 * groups,
            "a matched code assigns two slots per group",
        )?;

        let budget = pricing
            .get("budget")
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing arm budget".into()))?;
        require(
            text(budget.get("schema"), "budget schema")? == BUDGET_SCHEMA,
            "unknown packing budget schema",
        )?;
        let history = field(budget.get("history_bytes"), "history bytes")?;
        let repair_seconds = field(budget.get("repair_seconds"), "repair seconds")?;
        let audit_seconds = field(budget.get("audit_seconds"), "audit seconds")?;
        let shared_budget = field(budget.get("shared_bps"), "shared budget")?;
        let link_budget = field(budget.get("link_bps"), "link budget")?;
        let point_rate = field(budget.get("point_payload_bps"), "point payload rate")?;
        require(
            history > 0 && repair_seconds > 0 && audit_seconds > repair_seconds,
            "positive windows and a handback window are required",
        )?;
        require(
            shared_budget > 0 && link_budget > 0 && point_rate > 0,
            "positive channel and point budgets are required",
        )?;

        let geometry = pricing
            .get("geometry")
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing arm geometry".into()))?;
        let ranges = field(geometry.get("ranges"), "range count")?;
        let logical = field(geometry.get("logical_bytes"), "logical bytes")?;
        let stored = field(geometry.get("stored_bytes"), "coded bytes")?;
        let group_bytes = field(geometry.get("group_bytes"), "group bytes")?;
        let peak = field(geometry.get("peak_bytes"), "peak link bytes")?;
        let largest_piece = field(geometry.get("largest_piece_bytes"), "largest piece")?;
        require(
            ranges > 0 && logical > 0 && stored > 0 && group_bytes > 0,
            "positive range, logical and coded bytes are required",
        )?;
        require(
            field(geometry.get("history_bytes"), "geometry history")? == history,
            "arm geometry and budget disagree on the history",
        )?;
        require(
            mul(groups, group_bytes, "coded body")? == stored,
            "coded bytes are not the group count times the group size",
        )?;
        require(
            peak > 0 && peak <= stored && largest_piece > 0,
            "the measured helper peak is outside the coded body",
        )?;

        let point = pricing
            .get("point")
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing point price".into()))?;
        let point = Point {
            shard: field(point.get("shard_bytes"), "point shard bytes")?,
            proof: field(point.get("proof_bytes"), "point proof bytes")?,
            visit: field(point.get("visit_bytes"), "point visit bytes")?,
            total: field(point.get("total_bytes"), "point total bytes")?,
            bps: field(point.get("bps"), "point rate")?,
            records: field(point.get("proof_records"), "point proof records")?,
            reads: field(point.get("reads"), "point shard reads")?,
        };
        require(
            point.shard > 0 && point.reads > 0 && point.records > 0,
            "a point pass must read at least one shard byte and record",
        )?;
        require(
            add(&[point.shard, point.proof, point.visit], "point volume")? == point.total,
            "the point pass is not its shard, proof and visit bytes",
        )?;
        require(
            mul(PROOF, point.records, "point proofs")? == point.proof,
            "the point pass does not hold one verified record per range",
        )?;
        require(
            scale(point.total, point_rate, logical, "point rate")? == point.bps,
            "the recorded point rate disagrees with the measured pass",
        )?;

        let movement = field(pricing.pointer("/repair/movement_bps"), "movement rate")?;
        let scan = field(pricing.pointer("/repair/scan_bps"), "scan rate")?;
        let basis = Basis {
            groups,
            required,
            history,
            logical,
            repair_seconds,
            audit_seconds,
            stored,
            group_bytes,
            peak,
            movement,
            scan,
            point_bps: point.bps,
        };
        let (control, repair) = price::load(pricing, &basis)?;

        let screens = pricing
            .get("screens")
            .ok_or_else(|| qoredb_goals::GoalError::Invalid("missing arm screens".into()))?;
        screen(
            screens.get("usable_shared_bps"),
            shared_budget,
            4,
            5,
            "usable shared budget",
        )?;
        screen(
            screens.get("usable_link_bps"),
            link_budget,
            4,
            5,
            "usable link budget",
        )?;
        screen(
            screens.get("quarter_link_bps"),
            link_budget,
            1,
            5,
            "quarter link budget",
        )?;

        let manifest = text(pricing.get("manifest_sha256"), "range manifest")?;
        require(
            manifest.len() == 64 && manifest.bytes().all(|b| b.is_ascii_hexdigit()),
            "invalid range manifest digest",
        )?;

        Ok(Self {
            groups,
            required,
            slots: 2 * groups,
            ranges,
            logical,
            history,
            repair_seconds,
            audit_seconds,
            shared_budget,
            link_budget,
            point_rate,
            movement,
            scan,
            point,
            stored,
            group_bytes,
            peak,
            largest_piece,
            repair,
            control,
            restart: price::restart(raw)?,
            recorded: Recorded {
                shared: field(pricing.get("shared_bps"), "arm shared rate")?,
                link: field(pricing.get("link_bps"), "arm link rate")?,
                interrupted_shared: pricing
                    .get("interrupted_shared_bps")
                    .and_then(Value::as_u64),
            },
            manifest: manifest.to_owned(),
            budget: budget.clone(),
        })
    }

    /// The complete renewal body: donor reads, target write and read-back, catalog.
    pub(super) fn body(&self) -> Res<u64> {
        let body = sub(self.repair.sample, self.repair.cold_open, "renewal body")?;
        require(
            body == add(&[self.stored, self.control.catalog], "renewal body")?,
            "the renewal body is not the coded body plus the original catalog",
        )?;
        Ok(body)
    }

    /// The control's own complete group repair on its media.
    pub(super) fn control_body(&self) -> Res<u64> {
        let body = sub(self.control.sample, self.control.cold, "control body")?;
        require(
            body == add(&[self.control.stored, self.control.catalog], "control body")?,
            "the control body is not its coded body plus the original catalog",
        )?;
        Ok(body)
    }
}

pub(super) fn screen(
    value: Option<&Value>,
    budget: u64,
    num: u64,
    den: u64,
    what: &str,
) -> Res<()> {
    require(
        field(value, what)? == super::arithmetic::fraction(budget, num, den, what)?,
        "the recorded budget share is not the declared reserve",
    )
}
