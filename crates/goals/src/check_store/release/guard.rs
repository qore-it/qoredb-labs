//! Strict typed top-level guard for one saved check-store report.

use std::collections::BTreeSet;

use qoredb_goals::GoalError;
use serde::Deserialize;
use serde_json::Value;

use super::super::report::REPORT_SCHEMA;

pub(super) const TOOL: &str = "qoredb-goals check-store";
pub(super) const QUALIFICATION_REASON: &str = "Local black-box regression against one operator-supplied qoredb binary. Not multi-PB, product, durability or performance qualification.";

const MAX_FAILURES: usize = 65;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("invalid check-store report: {why}"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    pub(super) schema: String,
    pub(super) tool: String,
    pub(super) status: String,
    pub(super) qualification: Qualification,
    pub(super) binary: Artifact,
    pub(super) plan: Artifact,
    pub(super) work: String,
    pub(super) counts: Counts,
    pub(super) checks: Vec<Check>,
    pub(super) queries: Vec<Value>,
    pub(super) transactions: Vec<Value>,
    pub(super) deliveries: Vec<Value>,
    pub(super) ranges: Vec<Value>,
    pub(super) branch_inventory: Value,
    pub(super) group_publication: Value,
    pub(super) maintenance: Value,
    pub(super) partition: Value,
    pub(super) tier: Value,
    pub(super) tier_read: Value,
    pub(super) tier_cache: Value,
    pub(super) tier_mirror: Value,
    pub(super) tier_pool: Value,
    pub(super) tier_donors: Value,
    pub(super) compact: Value,
    pub(super) tier_code: Value,
    pub(super) packing: Value,
    pub(super) packing_plan: Value,
    pub(super) proofs: Value,
    pub(super) placement: Value,
    pub(super) window: Value,
    pub(super) scrub: Value,
    pub(super) extent: Value,
    pub(super) reflink: Value,
    pub(super) coverage: Coverage,
    pub(super) measured: Measured,
    #[serde(default)]
    pub(super) comparison: Option<Value>,
    pub(super) failures: Vec<String>,
    pub(super) limitations: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Qualification {
    pub(super) status: String,
    pub(super) reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Artifact {
    pub(super) path: String,
    pub(super) sha256: String,
    pub(super) bytes: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Counts {
    pub(super) total: u64,
    pub(super) passed: u64,
    pub(super) failed: u64,
    pub(super) unchecked: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Check {
    pub(super) id: String,
    pub(super) group: String,
    pub(super) status: String,
    pub(super) detail: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coverage {
    pub(super) documents: u64,
    pub(super) commits: u64,
    pub(super) queries: u64,
    pub(super) delete_mutations: u64,
    pub(super) restore_mutations: u64,
    pub(super) empty_documents: u64,
    pub(super) multi_version_entities: u64,
    pub(super) pinned_cut_queries: u64,
    pub(super) event_time_queries: u64,
    pub(super) all_queries: u64,
    pub(super) late_queries: u64,
}

impl Coverage {
    pub(super) fn matches(&self, other: &super::super::report::Coverage) -> bool {
        self.documents == other.documents
            && self.commits == other.commits
            && self.queries == other.queries
            && self.delete_mutations == other.delete_mutations
            && self.restore_mutations == other.restore_mutations
            && self.empty_documents == other.empty_documents
            && self.multi_version_entities == other.multi_version_entities
            && self.pinned_cut_queries == other.pinned_cut_queries
            && self.event_time_queries == other.event_time_queries
            && self.all_queries == other.all_queries
            && self.late_queries == other.late_queries
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Measured {
    pub(super) command_count: u64,
    pub(super) measured_ms_total: u64,
    pub(super) measured_ms_max: u64,
    pub(super) wall_ms: u64,
    pub(super) store_logical_bytes: Option<u64>,
    pub(super) store_physical_bytes: Option<u64>,
    pub(super) stored_frame_bytes: Option<u64>,
    pub(super) prefix_before_index_bytes: Option<u64>,
    pub(super) prefix_after_index_bytes: Option<u64>,
    pub(super) backup_physical_bytes: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BranchInventory {
    pub(super) store_id: Vec<u8>,
    pub(super) main_head: u64,
    pub(super) named_branches: u64,
    pub(super) branch_transactions: u64,
    pub(super) branch_decisions: u64,
    pub(super) events: u64,
    pub(super) logical_payload_bytes: u64,
    pub(super) stored_frame_bytes: u64,
}

fn object_or_null(value: &Value, field: &str) -> Result<(), GoalError> {
    if value.is_null() || value.is_object() {
        Ok(())
    } else {
        Err(invalid(&format!("{field} is not an object or null")))
    }
}

impl Report {
    pub(super) fn validate_probes(&self, plan: &super::plan::Plan) -> Result<(), GoalError> {
        let tx = [
            ("txn/commit", "committed"),
            ("txn/disjoint", "committed"),
            ("txn/stale", "conflict"),
            ("txn/claim", "committed"),
            ("txn/compete", "conflict"),
            ("txn/read", "read_only"),
            ("txn/atomic", "conflict"),
        ];
        if self.transactions.len() != tx.len()
            || self
                .transactions
                .iter()
                .zip(tx)
                .any(|(row, (id, outcome))| {
                    row["replayed"] != true
                        || row["restored"] != true
                        || row["outcome"]["request_id"] != id
                        || row["outcome"]["status"] != outcome
                        || row["outcome"]["store_id"] != self.branch_inventory["store_id"]
                })
        {
            return Err(invalid("transaction or replay observations disagree"));
        }
        let stream = [
            ("warehouse", false, 8, 10, 3),
            ("warehouse", false, 8, 10, 3),
            ("warehouse", false, 10, 11, 1),
            ("warehouse", false, 10, 11, 1),
            ("invoices", false, 8, 12, 6),
            ("warehouse", true, 10, 11, 1),
            ("warehouse", true, 11, 12, 2),
            ("warehouse", true, 12, 12, 0),
        ];
        if self.deliveries.len() != stream.len()
            || self.deliveries.iter().zip(stream).any(
                |(d, (name, restored, after, through, events))| {
                    d["name"] != name
                        || d["restored"] != restored
                        || d["after"] != after
                        || d["through"] != through
                        || d["events"] != events
                        || (events > 0
                            && !d["token_sha256"]
                                .as_str()
                                .is_some_and(qoredb_goals::canonical::is_sha256))
                },
            )
        {
            return Err(invalid(
                "missing or inconsistent stream and redelivery history",
            ));
        }
        if self.queries.len() != plan.queries.len()
            || self.queries.iter().zip(&plan.queries).any(|(q, expected)| {
                q["label"] != expected.label
                    || q["oracle_match"] != true
                    || q["restored_match"] != true
                    || q["automatic"]["matches_oracle"] != true
                    || q["restored"]["matches_oracle"] != true
            })
        {
            return Err(invalid("missing query, restore or oracle evidence"));
        }
        if self.ranges.len() != 86
            || self.ranges.iter().filter(|v| v["restored"] == true).count() != 4
        {
            return Err(invalid("incomplete range or restored-range evidence"));
        }
        if let Some(comparison) = &self.comparison
            && ["regressed", "lost_coverage"]
                .iter()
                .any(|&k| !comparison[k].as_array().is_some_and(Vec::is_empty))
        {
            return Err(invalid("reported regression or lost coverage"));
        }
        Ok(())
    }

    pub(super) fn parse(raw: &[u8]) -> Result<Self, GoalError> {
        if raw.is_empty() || raw.len() as u64 > super::MAX_REPORT_BYTES {
            return Err(invalid("report is empty or exceeds its bound"));
        }
        let report: Self = serde_json::from_slice(raw)
            .map_err(|error| invalid(&format!("strict top-level shape: {error}")))?;
        report.validate_top()?;
        Ok(report)
    }

    fn validate_top(&self) -> Result<(), GoalError> {
        if self.schema != REPORT_SCHEMA {
            return Err(invalid("report schema is not the current v24 schema"));
        }
        if self.tool != TOOL {
            return Err(invalid("wrong report tool"));
        }
        if self.qualification.status != "none" || self.qualification.reason != QUALIFICATION_REASON
        {
            return Err(invalid(
                "report qualification is not the ordinary nonqualifying one",
            ));
        }
        if !matches!(self.status.as_str(), "passed" | "failed") {
            return Err(invalid("report status is not passed or failed"));
        }
        if self.work.is_empty() || self.limitations.is_empty() {
            return Err(invalid("report work or limitations are empty"));
        }
        if self.failures.len() > MAX_FAILURES {
            return Err(invalid("report failures exceed the bounded log"));
        }
        if self.ranges.len() > 128
            || self.transactions.len() > 256
            || self.deliveries.len() > 256
            || !self.transactions.iter().all(Value::is_object)
            || !self.deliveries.iter().all(Value::is_object)
            || !self.ranges.iter().all(Value::is_object)
        {
            return Err(invalid(
                "report transaction, delivery or range rows are malformed",
            ));
        }
        for (field, value) in [
            ("branch_inventory", &self.branch_inventory),
            ("group_publication", &self.group_publication),
            ("maintenance", &self.maintenance),
            ("partition", &self.partition),
            ("tier", &self.tier),
            ("tier_read", &self.tier_read),
            ("tier_cache", &self.tier_cache),
            ("tier_mirror", &self.tier_mirror),
            ("tier_pool", &self.tier_pool),
            ("tier_donors", &self.tier_donors),
            ("compact", &self.compact),
            ("tier_code", &self.tier_code),
            ("packing", &self.packing),
            ("packing_plan", &self.packing_plan),
            ("proofs", &self.proofs),
            ("placement", &self.placement),
            ("window", &self.window),
            ("scrub", &self.scrub),
            ("extent", &self.extent),
            ("reflink", &self.reflink),
        ] {
            object_or_null(value, field)?;
        }
        if self
            .comparison
            .as_ref()
            .is_some_and(|value| !(value.is_null() || value.is_object()))
        {
            return Err(invalid("comparison is not an object or null"));
        }
        Ok(())
    }

    pub(super) fn parse_branch_inventory(&self) -> Result<Option<BranchInventory>, GoalError> {
        serde_json::from_value::<Option<BranchInventory>>(self.branch_inventory.clone())
            .map_err(|error| invalid(&format!("branch inventory: {error}")))
    }

    pub(super) fn validate_inventory(&self, expected: &[&str]) -> Result<(), GoalError> {
        let mut seen = BTreeSet::new();
        for row in &self.checks {
            if !matches!(row.status.as_str(), "pass" | "fail" | "unchecked") {
                return Err(invalid(&format!("unknown check status for {}", row.id)));
            }
            if row.group.is_empty() || row.detail.is_empty() {
                return Err(invalid(&format!(
                    "check {} lacks its group or detail",
                    row.id
                )));
            }
            if row.id.is_empty() || !expected.contains(&row.id.as_str()) {
                return Err(invalid(&format!("unknown check id {}", row.id)));
            }
            if !seen.insert(row.id.as_str()) {
                return Err(invalid(&format!("duplicate check id {}", row.id)));
            }
        }
        if self.checks.len() != expected.len() || seen.len() != expected.len() {
            return Err(invalid("incomplete check inventory"));
        }
        let count = |status: &str| {
            self.checks
                .iter()
                .filter(|row| row.status == status)
                .count() as u64
        };
        let (passed, failed, unchecked) = (count("pass"), count("fail"), count("unchecked"));
        if self.counts.total != expected.len() as u64
            || self.counts.passed != passed
            || self.counts.failed != failed
            || self.counts.unchecked != unchecked
            || passed
                .checked_add(failed)
                .and_then(|sum| sum.checked_add(unchecked))
                != Some(self.counts.total)
        {
            return Err(invalid("counters disagree with the check inventory"));
        }
        let clean = passed == self.counts.total
            && failed == 0
            && unchecked == 0
            && self.failures.is_empty();
        if (self.status == "passed") != clean {
            return Err(invalid(
                "report status disagrees with its checks and failures",
            ));
        }
        Ok(())
    }

    pub(super) fn check_status(&self, id: &str) -> Option<&str> {
        self.checks
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.status.as_str())
    }

    pub(super) fn passed(&self) -> bool {
        self.status == "passed"
    }
}
