//! Persistent, non-promoting local history for `check-store` runs.
use std::path::Path;
use std::process::ExitCode;

use qoredb_goals::GoalError;
use serde::Deserialize;

use super::progress::Baseline;
use super::report::{Artifact, Coverage, Measured, RangeRow};
use store::{Check, Entry, History, Metrics, Paired, count, is_digest};

mod ranges;
mod store;
mod view;

const HISTORY_SCHEMA: &str = store::HISTORY_SCHEMA;
const MAX_REPORT_BYTES: u64 = 4 * 1024 * 1024;

pub(crate) fn run(cli: &crate::Cli) -> Result<ExitCode, GoalError> {
    let dir = cli
        .flags
        .get("history")
        .ok_or_else(|| GoalError::Invalid("missing required --history".into()))?;
    if let Some(path) = cli.flags.get("record") {
        record(Path::new(dir), &crate::read_bytes(path)?)?;
    }
    let history = History::open(Path::new(dir), false)?;
    if cli.json {
        crate::print_json(&view::build(&history.entries))?;
    } else {
        view::print(&history.entries);
    }
    Ok(ExitCode::SUCCESS)
}

/// Save one completed `check-store` report, passing or failed. Re-recording the
/// same report bytes is a no-op.
pub(super) fn record(dir: &Path, bytes: &[u8]) -> Result<(), GoalError> {
    let entry = build_entry(bytes)?;
    History::open(dir, true)?.append(entry)
}

#[derive(Deserialize)]
struct Source {
    schema: String,
    tool: String,
    qualification: Qualification,
    status: String,
    plan: Artifact,
    binary: Artifact,
    measured: Measured,
    queries: Vec<SourceQuery>,
    ranges: Option<Vec<RangeRow>>,
    group_publication: Option<crate::bench_server::report::Publication>,
    maintenance: Option<super::maintenance::Observation>,
    partition: Option<super::partition::Observation>,
    tier: Option<super::tier::Observation>,
    tier_read: Option<super::tier_read::Observation>,
    tier_cache: Option<super::tier_cache::Observation>,
    tier_mirror: Option<super::tier_mirror::Observation>,
    tier_pool: Option<super::tier_pool::Observation>,
    tier_donors: Option<super::donors::Observation>,
    compact: Option<super::compact::Observation>,
    tier_code: Option<super::tier_code::Observation>,
    packing: Option<super::packing::Observation>,
    packing_plan: Option<super::packing_plan::Observation>,
    proofs: Option<super::proofs::Observation>,
    placement: Option<super::placement::Observation>,
    window: Option<super::window::Observation>,
    scrub: Option<super::scrub::Observation>,
    extent: Option<super::extent::Observation>,
    reflink: Option<Box<super::reflink::Observation>>,
    coverage: Coverage,
    failures: Vec<String>,
}

#[derive(Deserialize)]
struct Qualification {
    status: String,
}

#[derive(Deserialize)]
struct SourceQuery {
    #[serde(default)]
    index_vs_scan: Option<bool>,
    #[serde(default)]
    automatic: Option<SourceRun>,
    #[serde(default)]
    scan: Option<SourceRun>,
}

#[derive(Deserialize)]
struct SourceRun {
    decoded_bytes: u64,
    path: String,
    matches_oracle: bool,
}

/// Reuse the report validation behind history recording without writing.
pub(in crate::check_store) fn validate_report(bytes: &[u8]) -> Result<(), GoalError> {
    build_entry(bytes).map(|_| ())
}

fn build_entry(bytes: &[u8]) -> Result<Entry, GoalError> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err(GoalError::Invalid(
            "report is empty or exceeds its bound".into(),
        ));
    }
    let source: Source = serde_json::from_slice(bytes)
        .map_err(|error| GoalError::Invalid(format!("report is not valid JSON: {error}")))?;
    if source.tool != "qoredb-goals check-store" || source.qualification.status != "none" {
        return Err(GoalError::Invalid(
            "history requires a non-qualifying check-store report".into(),
        ));
    }
    if !matches!(source.status.as_str(), "passed" | "failed") {
        return Err(GoalError::Invalid(
            "report status is not passed or failed".into(),
        ));
    }
    if !is_digest(&source.plan.sha256) || !is_digest(&source.binary.sha256) {
        return Err(GoalError::Invalid(
            "report artifact digest is malformed".into(),
        ));
    }
    let baseline = Baseline::parse(bytes, &source.plan.sha256)?;
    if baseline.binary != source.binary.sha256 {
        return Err(GoalError::Invalid(
            "report binary digest disagrees with its validator".into(),
        ));
    }
    let checks: Vec<Check> = baseline
        .outcomes
        .into_iter()
        .map(|(id, status)| Check { id, status })
        .collect();
    let counts = count(&checks);
    if source.status == "passed" && (counts.passed != counts.total || !source.failures.is_empty()) {
        return Err(GoalError::Invalid(
            "passing report contradicts its checks".into(),
        ));
    }
    if source.queries.len() as u64 != source.coverage.queries
        || source.queries.len() > super::plan::MAX_QUERIES
    {
        return Err(GoalError::Invalid("wrong query coverage in report".into()));
    }
    let metrics = metrics(&source)?;
    let entry = Entry {
        schema: HISTORY_SCHEMA.into(),
        sequence: 0,
        previous: None,
        report_sha256: baseline.digest,
        report_schema: source.schema,
        status: source.status,
        plan_sha256: source.plan.sha256,
        plan_bytes: source.plan.bytes,
        binary_sha256: source.binary.sha256,
        binary_bytes: source.binary.bytes,
        counts,
        checks,
        coverage: source.coverage,
        metrics,
    };
    ranges::validate(&entry)?;
    Ok(entry)
}

fn metrics(source: &Source) -> Result<Metrics, GoalError> {
    let measured = &source.measured;
    let mut paired = None;
    for query in &source.queries {
        if query.index_vs_scan != Some(true) {
            continue;
        }
        let (Some(index), Some(scan)) = (&query.automatic, &query.scan) else {
            return Err(GoalError::Invalid(
                "paired query lacks a measured path".into(),
            ));
        };
        if index.path != "index"
            || scan.path != "scan"
            || !index.matches_oracle
            || !scan.matches_oracle
        {
            return Err(GoalError::Invalid(
                "invalid index versus scan comparison".into(),
            ));
        }
        let pair = paired.get_or_insert(Paired {
            queries: 0,
            index_decoded_bytes: 0,
            scan_decoded_bytes: 0,
        });
        pair.queries = pair.queries.saturating_add(1);
        pair.index_decoded_bytes = pair
            .index_decoded_bytes
            .checked_add(index.decoded_bytes)
            .ok_or_else(|| GoalError::Invalid("paired decoded bytes overflow".into()))?;
        pair.scan_decoded_bytes = pair
            .scan_decoded_bytes
            .checked_add(scan.decoded_bytes)
            .ok_or_else(|| GoalError::Invalid("paired decoded bytes overflow".into()))?;
    }
    Ok(Metrics {
        commands: measured.command_count,
        measured_ms_total: measured.measured_ms_total,
        wall_ms: measured.wall_ms,
        store_logical_bytes: measured.store_logical_bytes,
        store_physical_bytes: measured.store_physical_bytes,
        paired,
        ranges: ranges::total(source)?,
        group_publication: source.group_publication,
        maintenance: source.maintenance,
        partition: source.partition,
        tier: source.tier,
        tier_read: source.tier_read,
        tier_cache: source.tier_cache,
        tier_mirror: source.tier_mirror,
        tier_pool: source.tier_pool,
        tier_donors: source.tier_donors,
        compact: source.compact,
        tier_code: source.tier_code,
        packing: source.packing,
        packing_plan: source.packing_plan,
        proofs: source.proofs,
        placement: source.placement.clone(),
        window: source.window.clone(),
        scrub: source.scrub.clone(),
        extent: source.extent.clone(),
        reflink: source.reflink.clone(),
    })
}

fn validate_publication(entry: &Entry) -> Result<(), GoalError> {
    let passed = entry
        .checks
        .iter()
        .any(|c| c.id == "ingest.grouped" && c.status == "pass");
    let stats = entry.metrics.group_publication;
    super::progress::validate_publication(passed, stats)
}

#[cfg(test)]
mod tests;
