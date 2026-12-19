use qoredb_goals::GoalError;
use qoredb_goals::canonical::{is_sha256, sha256_hex};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::super::super::evidence::{ArmEvidence, EvidenceBundle, array, number, object, text};
use super::super::super::fail;
use super::{Obs, add, sum_array};

const PERIOD_NS: u64 = 125_000_000;
const DEADLINE_NS: u64 = 40_000_000;
const POLICY_FIELDS: [&str; 11] = [
    "eligible",
    "inferred",
    "attempted",
    "withheld",
    "useful",
    "missed_savings",
    "retained_savings",
    "avoided_waste",
    "rule_fallbacks",
    "inference_ns",
    "measurement_ns",
];

pub(super) fn run(
    name: &'static str,
    arm: &ArmEvidence,
    bundle: &EvidenceBundle,
) -> Result<Obs, GoalError> {
    let report = &arm.report;
    let summary = &arm.summary;
    let mixed = &summary["mixed"];
    let policy = object(&report["policy"], "policy")?;
    let mut policy_totals = BTreeMap::new();
    for field in POLICY_FIELDS {
        let earlier = number(&policy["before"][field], field)?;
        let shifted = number(&policy["shifted"][field], field)?;
        policy_totals.insert(field.to_string(), add(earlier, shifted, field)?);
    }
    let auto_totals = serde_json::to_value(&policy_totals)?;

    let restored = object(&report["restored"], "restored")?;
    let regenerated = object(&restored["regenerated"], "regenerated")?;
    let losses = array(&report["losses"], "losses")?;
    let mut loss_rows = Vec::new();
    let mut recovery_max = 0u64;
    let mut child_max = 0u64;
    for loss in losses {
        let recovery_ns = number(&loss["recovery_ns"], "recovery_ns")?;
        let child_ns = number(&loss["child_ns"], "child_ns")?;
        recovery_max = recovery_max.max(recovery_ns);
        child_max = child_max.max(child_ns);
        loss_rows.push(json!({
            "position": loss["position"],
            "phase": loss["phase"],
            "signal": loss["signal"],
            "recovered_slot": loss["recovered"]["slot"],
            "changed_rejected": loss["changed_rejected"],
            "recovery_ns": recovery_ns,
            "child_ns": child_ns,
        }));
    }
    let restored_value = json!({
        "restore_ns": restored["restore_ns"],
        "restore_check_ns": restored["restore_check_ns"],
        "certified": restored["certified"],
        "direct": restored["direct"],
        "exams": restored["exams"],
        "voters": array(&restored["voters"], "restored voters")?.len(),
        "regenerated": restored["regenerated"],
    });

    let mut exam_points = 0u64;
    let mut exam_ranges = 0u64;
    let mut exam_pages = 0u64;
    let mut exam_hits = 0u64;
    let mut exam_deliveries = 0u64;
    let mut exam_feed_pages = 0u64;
    for exam in &arm.exams {
        exam_points = add(
            exam_points,
            number(&exam["points"], "exam points")?,
            "points",
        )?;
        exam_ranges = add(
            exam_ranges,
            number(&exam["ranges"], "exam ranges")?,
            "ranges",
        )?;
        exam_pages = add(exam_pages, number(&exam["pages"], "exam pages")?, "pages")?;
        exam_hits = add(exam_hits, number(&exam["hits"], "exam hits")?, "hits")?;
        exam_deliveries = add(
            exam_deliveries,
            number(&exam["deliveries"], "exam deliveries")?,
            "deliveries",
        )?;
        exam_feed_pages = add(
            exam_feed_pages,
            number(&exam["feed_pages"], "exam feed_pages")?,
            "feed_pages",
        )?;
    }
    let published = array(&report["published_reads"], "published_reads")?;
    let mut visit_pages = 0u64;
    let mut visit_read_ns = 0u64;
    let mut visit_refresh_ns = 0u64;
    let mut answers = Vec::new();
    for visit in published {
        visit_pages = add(
            visit_pages,
            number(&visit["pages"], "visit pages")?,
            "visit pages",
        )?;
        visit_read_ns = add(
            visit_read_ns,
            number(&visit["read_ns"], "visit read_ns")?,
            "visit read_ns",
        )?;
        visit_refresh_ns = add(
            visit_refresh_ns,
            number(&visit["refresh_ns"], "visit refresh_ns")?,
            "visit refresh_ns",
        )?;
        let answer = text(&visit["answers"], "visit answers")?;
        if !is_sha256(answer) {
            return Err(fail("invalid published read answer digest"));
        }
        answers.push(visit["answers"].clone());
    }
    let answers_digest = sha256_hex(&serde_json::to_vec(&Value::Array(answers))?);

    let subscriber = object(&report["subscriber"], "subscriber")?;
    let positions = array(&subscriber["positions"], "subscriber positions")?;
    let positions_digest = sha256_hex(&serde_json::to_vec(&Value::Array(positions.clone()))?);

    let network = object(&report["network"], "network")?;
    let resources = object(&report["resources"], "resources")?;
    let initial = object(&resources["initial_authority"], "initial_authority")?;
    let authority = object(&resources["authority"], "authority")?;
    let projection = object(&resources["projection"], "projection")?;
    let promoted_retries = number(&report["promoted_retries"], "promoted_retries")?;

    let mut observed = BTreeMap::new();
    for (prefix, source, fields) in [
        (
            "mixed_",
            mixed,
            "groups positions useful rate_bps drained_bps timely p50_ns p99_ns read_p99_ns copy_bytes peak_backlog overlapped_groups audit_peak",
        ),
        (
            "",
            summary,
            "projection_bytes moves packs inferences backup_bytes authority_bytes",
        ),
        (
            "restored_",
            restored,
            "restore_ns restore_check_ns certified direct exams",
        ),
        ("regenerated_", regenerated, "views points queries"),
        ("subscriber_", subscriber, "results initial following pages"),
        (
            "network_",
            network,
            "calls unavailable request_bytes reply_bytes",
        ),
        ("resources_", resources, "open_ns total_ns backup_ns"),
        ("initial_authority_", initial, "files apparent allocated"),
        ("authority_", authority, "files apparent allocated"),
        ("projection_", projection, "files apparent allocated"),
    ] {
        for key in fields.split_whitespace() {
            observed.insert(format!("{prefix}{key}"), number(&source[key], key)?);
        }
    }
    for key in ["service_ns", "accept_ns", "learn_ns", "queue_ns"] {
        observed.insert(format!("network_{key}"), sum_array(&network[key], key)?);
    }
    for (key, n) in [
        ("loss_recovery_ns_max", recovery_max),
        ("loss_child_ns_max", child_max),
        ("exam_points", exam_points),
        ("exam_ranges", exam_ranges),
        ("exam_pages", exam_pages),
        ("exam_hits", exam_hits),
        ("exam_deliveries", exam_deliveries),
        ("exam_feed_pages", exam_feed_pages),
        ("published_reads", published.len() as u64),
        ("visit_pages", visit_pages),
        ("visit_read_ns", visit_read_ns),
        ("visit_refresh_ns", visit_refresh_ns),
        ("subscriber_positions", positions.len() as u64),
        ("promoted_retries", promoted_retries),
    ] {
        observed.insert(key.into(), n);
    }
    for (field, n) in policy_totals {
        observed.insert(format!("policy_{field}"), n);
    }

    let mut flags = BTreeMap::new();
    flags.insert(
        "mixed_screen".into(),
        mixed["screen"]
            .as_bool()
            .ok_or_else(|| fail("mixed screen is not boolean"))?,
    );
    flags.insert(
        "rollback_rolled_back".into(),
        policy["rolled_back"]
            .as_bool()
            .ok_or_else(|| fail("rollback flag is not boolean"))?,
    );
    flags.insert(
        "policy_after_shift".into(),
        policy["after_shift"]
            .as_bool()
            .ok_or_else(|| fail("after_shift flag is not boolean"))?,
    );
    flags.insert("energy_measured".into(), false);

    let mut digests = BTreeMap::new();
    for (key, value) in [
        ("history", bundle.history.as_str()),
        ("outcomes", text(&report["outcomes"], "outcomes")?),
        ("results", text(&report["results"], "results")?),
        ("seal", text(&report["seal"], "seal")?),
        (
            "subscriber",
            text(&subscriber["saved_sha256"], "subscriber digest")?,
        ),
        ("answers", answers_digest.as_str()),
        ("positions", positions_digest.as_str()),
        ("head", text(&report["head"]["digest"], "head digest")?),
        ("evidence", bundle.evidence_sha.as_str()),
    ] {
        digests.insert(key.to_string(), value.to_string());
    }

    let ids = json!({
        "arm": name,
        "domain": report["config"]["domain"],
        "placement": report["config"]["placement"],
        "generation": report["config"]["generation"],
        "seed": bundle.evidence["seed"],
        "seal": report["seal"],
        "head_slot": report["head"]["slot"],
        "head_policy": report["head"]["policy"],
        "head_digest": report["head"]["digest"],
    });
    let digests_value = serde_json::to_value(&digests)?;
    let checks = report["checks"].clone();
    let value = json!({
        "history": bundle.history,
        "head": report["head"],
        "checks": checks,
        "ids": ids,
        "digests": digests_value,
        "mixed_ack_deadline": {
            "period_ns": PERIOD_NS,
            "deadline_ns": DEADLINE_NS,
            "bill": mixed,
        },
        "recovery": {
            "restored": restored_value,
            "losses": loss_rows,
        },
        "refusal": {
            "count": array(&report["refused"], "refused")?.len(),
            "names": report["refused"],
        },
        "branches": {
            "exam_points":exam_points,
            "voters": array(&report["voters"], "voters")?.len(),
            "voter_members": array(&report["voters"], "voters")?
                .iter()
                .map(|voter| voter["snapshot"]["member"].clone())
                .collect::<Vec<_>>(),
            "projection_entries": array(&report["projection"], "projection")?.len(),
            "reopened_entries": array(&report["reopened_projection"], "reopened_projection")?.len(),
            "transitions": array(&report["transitions"], "transitions")?.len(),
            "checks": checks,
            "losses": losses.len(),
        },
        "range": {
            "published_reads": published.len(),
            "visit_pages": visit_pages,
            "visit_read_ns": visit_read_ns,
            "visit_refresh_ns": visit_refresh_ns,
            "exam_ranges": exam_ranges,
            "exam_pages": exam_pages,
            "answers_digest": answers_digest,
        },
        "search": {
            "exams": arm.exams.len(),
            "exam_hits": exam_hits,
            "exam_pages": exam_pages,
            "exam_deliveries": exam_deliveries,
            "exam_feed_pages": exam_feed_pages,
        },
        "subscription": {
            "results": subscriber["results"],
            "initial": subscriber["initial"],
            "following": subscriber["following"],
            "pages": subscriber["pages"],
            "positions": positions.len(),
            "positions_sha256": positions_digest,
            "saved_sha256": subscriber["saved_sha256"],
        },
        "retry": {
            "promoted_retries": promoted_retries,
            "restored_certified": restored["certified"],
            "restored_direct": restored["direct"],
            "changed_rejected": loss_rows.iter().filter(|row| row["changed_rejected"] == json!(true)).count(),
        },
        "automatic_actions": {
            "before": policy["before"],
            "shifted": policy["shifted"],
            "totals": auto_totals,
        },
        "rollback": {
            "rolled_back": policy["rolled_back"],
            "after_shift": policy["after_shift"],
        },
        "cost": {
            "projection_bytes": summary["projection_bytes"],
            "moves": summary["moves"],
            "packs": summary["packs"],
            "backup_bytes": summary["backup_bytes"],
            "authority_bytes": summary["authority_bytes"],
            "resources": {
                "open_ns": resources["open_ns"],
                "total_ns": resources["total_ns"],
                "backup_ns": resources["backup_ns"],
                "initial_authority": resources["initial_authority"],
                "authority": resources["authority"],
                "projection": resources["projection"],
                "energy_joules": resources["energy_joules"],
                "process": {
                    "start": resources["start"],
                    "before_mixed": resources["before_mixed"],
                    "after_mixed": resources["after_mixed"],
                    "done": resources["done"],
                },
            },
            "network": network,
        },
        "energy": {
            "measured": false,
            "joules": Value::Null,
            "gap": "energy_not_measured",
        },
    });
    Ok(Obs {
        value,
        metrics: observed,
        flags,
        digests,
    })
}
