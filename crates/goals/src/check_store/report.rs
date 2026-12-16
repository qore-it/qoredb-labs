//! Machine-readable check-store report and bounded check log.

use std::path::Path;
use std::time::Instant;

use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

use super::process::Meter;

use super::plan::{self, Phase, Plan};

pub const REPORT_SCHEMA: &str = "qoredb-goals/check-store-report/v24";
const MAX_FAILURES: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Artifact {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Qualification {
    pub status: &'static str,
    pub reason: &'static str,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckRow {
    pub id: String,
    pub group: &'static str,
    pub status: &'static str,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Counts {
    pub total: u64,
    pub passed: u64,
    pub failed: u64,
    pub unchecked: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct RunRow {
    pub path: String,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: u64,
    pub examined: u64,
    pub decoded_bytes: u64,
    pub elapsed_ms: u64,
    pub matches_oracle: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct QueryRow {
    pub label: String,
    pub phase: &'static str,
    pub selector: String,
    pub cut: u64,
    pub terms: Vec<String>,
    pub documents: u64,
    pub tokens: u64,
    pub total_hits: u64,
    pub sparse: bool,
    pub pre_index: Option<RunRow>,
    pub partial: Option<RunRow>,
    pub automatic: Option<RunRow>,
    pub scan: Option<RunRow>,
    pub pagination_pages: Option<u64>,
    pub restored: Option<RunRow>,
    pub oracle_match: bool,
    pub index_vs_scan: Option<bool>,
    pub restored_match: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct Coverage {
    pub documents: u64,
    pub commits: u64,
    pub queries: u64,
    pub delete_mutations: u64,
    pub restore_mutations: u64,
    pub empty_documents: u64,
    pub multi_version_entities: u64,
    pub pinned_cut_queries: u64,
    pub event_time_queries: u64,
    pub all_queries: u64,
    pub late_queries: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Measured {
    pub command_count: u64,
    pub measured_ms_total: u64,
    pub measured_ms_max: u64,
    pub wall_ms: u64,
    pub store_logical_bytes: Option<u64>,
    pub store_physical_bytes: Option<u64>,
    pub stored_frame_bytes: Option<u64>,
    pub prefix_before_index_bytes: Option<u64>,
    pub prefix_after_index_bytes: Option<u64>,
    pub backup_physical_bytes: Option<u64>,
}

#[derive(Debug, Serialize)]
pub struct TransactionRow {
    pub outcome: serde_json::Value,
    pub replayed: bool,
    pub restored: bool,
}

#[derive(Debug, Serialize)]
pub struct DeliveryRow {
    pub name: String,
    pub restored: bool,
    pub cut: u64,
    pub after: u64,
    pub through: u64,
    pub events: usize,
    pub decoded_bytes: u64,
    pub token_sha256: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct RangeRow {
    pub branch: String,
    pub cut: u64,
    pub selector: String,
    pub filters: Vec<String>,
    pub row_limit: usize,
    pub examined_limit: u64,
    pub restored: bool,
    pub pages: usize,
    pub empty_pages: usize,
    pub items: usize,
    pub examined: u64,
    pub decoded_bytes: u64,
    pub skipped: u64,
    pub verified_versions: u64,
    pub elapsed_ms: u64,
}

#[derive(Debug, Serialize)]
pub struct Report {
    pub schema: &'static str,
    pub tool: &'static str,
    pub status: &'static str,
    pub qualification: Qualification,
    pub binary: Artifact,
    pub plan: Artifact,
    pub work: String,
    pub counts: Counts,
    pub checks: Vec<CheckRow>,
    pub queries: Vec<QueryRow>,
    pub transactions: Vec<TransactionRow>,
    pub deliveries: Vec<DeliveryRow>,
    pub ranges: Vec<RangeRow>,
    pub branch_inventory: Option<serde_json::Value>,
    pub group_publication: Option<crate::bench_server::report::Publication>,
    pub maintenance: Option<super::maintenance::Observation>,
    pub partition: Option<super::partition::Observation>,
    pub tier: Option<super::tier::Observation>,
    pub tier_read: Option<super::tier_read::Observation>,
    pub tier_cache: Option<super::tier_cache::Observation>,
    pub tier_mirror: Option<super::tier_mirror::Observation>,
    pub tier_pool: Option<super::tier_pool::Observation>,
    pub tier_donors: Option<super::donors::Observation>,
    pub compact: Option<super::compact::Observation>,
    pub tier_code: Option<super::tier_code::Observation>,
    pub packing: Option<super::packing::Observation>,
    pub packing_plan: Option<super::packing_plan::Observation>,
    pub proofs: Option<super::proofs::Observation>,
    pub placement: Option<super::placement::Observation>,
    pub window: Option<super::window::Observation>,
    pub scrub: Option<super::scrub::Observation>,
    pub extent: Option<super::extent::Observation>,
    pub reflink: Option<Box<super::reflink::Observation>>,
    pub coverage: Coverage,
    pub measured: Measured,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparison: Option<super::progress::Delta>,
    pub failures: Vec<String>,
    pub limitations: Vec<String>,
}

pub struct Session {
    pub binary: Artifact,
    pub plan: Artifact,
    pub work: String,
    pub progress: bool,
    pub checks: Vec<CheckRow>,
    pub queries: Vec<QueryRow>,
    pub transactions: Vec<TransactionRow>,
    pub deliveries: Vec<DeliveryRow>,
    pub ranges: Vec<RangeRow>,
    pub branch_inventory: Option<serde_json::Value>,
    pub group_publication: Option<crate::bench_server::report::Publication>,
    pub maintenance: Option<super::maintenance::Observation>,
    pub partition: Option<super::partition::Observation>,
    pub tier: Option<super::tier::Observation>,
    pub tier_read: Option<super::tier_read::Observation>,
    pub tier_cache: Option<super::tier_cache::Observation>,
    pub tier_mirror: Option<super::tier_mirror::Observation>,
    pub tier_pool: Option<super::tier_pool::Observation>,
    pub tier_donors: Option<super::donors::Observation>,
    pub compact: Option<super::compact::Observation>,
    pub tier_code: Option<super::tier_code::Observation>,
    pub packing: Option<super::packing::Observation>,
    pub packing_plan: Option<super::packing_plan::Observation>,
    pub proofs: Option<super::proofs::Observation>,
    pub placement: Option<super::placement::Observation>,
    pub window: Option<super::window::Observation>,
    pub scrub: Option<super::scrub::Observation>,
    pub extent: Option<super::extent::Observation>,
    pub reflink: Option<Box<super::reflink::Observation>>,
    pub failures: Vec<String>,
    pub coverage: Coverage,
    pub meter: Meter,
    pub store_logical_bytes: Option<u64>,
    pub store_physical_bytes: Option<u64>,
    pub stored_frame_bytes: Option<u64>,
    pub prefix_before_index_bytes: Option<u64>,
    pub prefix_after_index_bytes: Option<u64>,
    pub backup_physical_bytes: Option<u64>,
    started: Instant,
}

impl Session {
    pub fn new(binary: Artifact, plan: Artifact, work: String, progress: bool) -> Self {
        Session {
            binary,
            plan,
            work,
            progress,
            checks: Vec::new(),
            queries: Vec::new(),
            transactions: Vec::new(),
            deliveries: Vec::new(),
            ranges: Vec::new(),
            branch_inventory: None,
            group_publication: None,
            maintenance: None,
            partition: None,
            tier: None,
            tier_read: None,
            tier_cache: None,
            tier_mirror: None,
            tier_pool: None,
            tier_donors: None,
            compact: None,
            tier_code: None,
            packing: None,
            packing_plan: None,
            proofs: None,
            placement: None,
            window: None,
            scrub: None,
            extent: None,
            reflink: None,
            failures: Vec::new(),
            coverage: Coverage::default(),
            meter: Meter::default(),
            store_logical_bytes: None,
            store_physical_bytes: None,
            stored_frame_bytes: None,
            prefix_before_index_bytes: None,
            prefix_after_index_bytes: None,
            backup_physical_bytes: None,
            started: Instant::now(),
        }
    }

    pub fn record(&mut self, id: &str, group: &'static str, ok: bool, detail: String) {
        if !ok {
            self.push_failure(format!("{id}: {detail}"));
        }
        self.checks.push(CheckRow {
            id: id.into(),
            group,
            status: if ok { "pass" } else { "fail" },
            detail: detail.clone(),
        });
        self.tell(if ok { "ok" } else { "FAIL" }, id, &detail);
    }

    pub fn unchecked(&mut self, id: &str, group: &'static str, detail: String) {
        self.push_failure(format!("{id}: unchecked: {detail}"));
        self.checks.push(CheckRow {
            id: id.into(),
            group,
            status: "unchecked",
            detail: detail.clone(),
        });
        self.tell("UNCHECKED", id, &detail);
    }

    pub fn fail(&mut self, id: &str, group: &'static str, detail: String) {
        self.record(id, group, false, detail);
    }

    pub fn note(&mut self, message: String) {
        self.push_failure(message);
    }

    pub fn query(&mut self, label: &str) -> Option<&mut QueryRow> {
        self.queries.iter_mut().find(|row| row.label == label)
    }

    pub fn finish(mut self) -> Report {
        for row in &mut self.queries {
            row.oracle_match = row.automatic.as_ref().is_some_and(|r| r.matches_oracle)
                && row.restored.as_ref().is_some_and(|r| r.matches_oracle)
                && row.restored_match == Some(true)
                && (row.phase == "late"
                    || (row.pre_index.as_ref().is_some_and(|r| r.matches_oracle)
                        && row.partial.as_ref().is_some_and(|r| r.matches_oracle)))
                && (row.automatic.as_ref().is_some_and(|r| r.path == "scan")
                    || (row.scan.as_ref().is_some_and(|r| r.matches_oracle)
                        && row.index_vs_scan == Some(true)));
        }
        if self.queries.iter().any(|q| !q.oracle_match) && self.failures.is_empty() {
            self.note("not all queries were verified".into());
        }
        let passed = self
            .checks
            .iter()
            .filter(|check| check.status == "pass")
            .count() as u64;
        let failed = self
            .checks
            .iter()
            .filter(|check| check.status == "fail")
            .count() as u64;
        let unchecked = self
            .checks
            .iter()
            .filter(|check| check.status == "unchecked")
            .count() as u64;
        let counts = Counts {
            total: self.checks.len() as u64,
            passed,
            failed,
            unchecked,
        };
        let status = if passed > 0 && failed == 0 && unchecked == 0 && self.failures.is_empty() {
            "passed"
        } else {
            "failed"
        };
        Report {
            schema: REPORT_SCHEMA,
            tool: "qoredb-goals check-store",
            status,
            qualification: Qualification {
                status: "none",
                reason: "Local black-box regression against one operator-supplied qoredb binary. Not multi-PB, product, durability or performance qualification.",
            },
            binary: self.binary,
            plan: self.plan,
            work: self.work,
            counts,
            checks: self.checks,
            queries: self.queries,
            transactions: self.transactions,
            deliveries: self.deliveries,
            ranges: self.ranges,
            branch_inventory: self.branch_inventory,
            group_publication:self.group_publication,
            maintenance:self.maintenance,
            partition: self.partition,
            tier: self.tier,
            tier_read: self.tier_read,
            tier_cache: self.tier_cache,
            tier_mirror: self.tier_mirror,
            tier_pool: self.tier_pool,
            tier_donors: self.tier_donors,
            compact: self.compact,
            tier_code: self.tier_code,
            packing: self.packing,
            packing_plan: self.packing_plan,
            proofs: self.proofs,
            placement: self.placement,
            window: self.window,
            scrub: self.scrub,
            extent: self.extent,
            reflink: self.reflink,
            coverage: self.coverage,
            comparison: None,
            measured: Measured {
                command_count: self.meter.commands,
                measured_ms_total: self.meter.total_ms,
                measured_ms_max: self.meter.max_ms,
                wall_ms: self.started.elapsed().as_millis() as u64,
                store_logical_bytes: self.store_logical_bytes,
                store_physical_bytes: self.store_physical_bytes,
                stored_frame_bytes: self.stored_frame_bytes,
                prefix_before_index_bytes: self.prefix_before_index_bytes,
                prefix_after_index_bytes: self.prefix_after_index_bytes,
                backup_physical_bytes: self.backup_physical_bytes,
            },
            failures: self.failures,
            limitations: vec![
                "Answers are replayed from the generated plan, not copied from the binary.".into(),
                "decoded_bytes and elapsed_ms are observed on this host for these inputs; they are not a capacity, latency or throughput claim.".into(),
                "The binary path is operator-supplied and local; its SHA-256 binds bytes, not provenance or review.".into(),
                "A passing run covers only the behaviours this bounded plan exercises.".into(),
            ],
        }
    }

    fn push_failure(&mut self, failure: String) {
        if self.failures.len() < MAX_FAILURES {
            self.failures.push(failure);
        } else if self.failures.len() == MAX_FAILURES {
            self.failures.push("more failures suppressed".into());
        }
    }

    fn tell(&self, verdict: &str, id: &str, detail: &str) {
        if self.progress {
            println!("{verdict:<9} {id}: {detail}");
        }
    }
}

pub fn record_coverage(session: &mut Session, plan: &Plan) {
    let mut coverage = Coverage {
        documents: plan.documents.len() as u64,
        commits: plan.commits.len() as u64,
        queries: plan.queries.len() as u64,
        ..Coverage::default()
    };
    let mut versions: std::collections::BTreeMap<&str, u64> = std::collections::BTreeMap::new();
    for commit in &plan.commits {
        for mutation in &commit.mutations {
            match mutation.op {
                plan::Op::Delete => coverage.delete_mutations += 1,
                plan::Op::Restore => coverage.restore_mutations += 1,
                plan::Op::Put => {}
            }
            *versions.entry(mutation.entity.as_str()).or_default() += 1;
        }
    }
    coverage.multi_version_entities = versions.values().filter(|count| **count > 1).count() as u64;
    coverage.empty_documents = plan
        .documents
        .iter()
        .filter(|document| document.text.is_empty())
        .count() as u64;
    for query in &plan.queries {
        if query.at.is_some() {
            coverage.pinned_cut_queries += 1;
        }
        match query.selector.kind {
            plan::SelectorKind::EventTime => coverage.event_time_queries += 1,
            plan::SelectorKind::All => coverage.all_queries += 1,
            _ => {}
        }
        if query.phase == Phase::Late {
            coverage.late_queries += 1;
        }
    }
    session.coverage = coverage;
}

pub fn write(path: &Path, report: &Report) -> Result<Vec<u8>, GoalError> {
    use std::io::Write;
    let bytes = serde_json::to_vec_pretty(report)?;
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    Ok(bytes)
}
