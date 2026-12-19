use qoredb_goals::GoalError;
use qoredb_goals::canonical::is_sha256;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::bill::bill;
use super::{FINAL, add, array, fail, number, object, text};

const PROJECTED_CHECKS: [&str; 7] = [
    "changed_selector",
    "previous_generation",
    "cross_actor",
    "cross_branch",
    "pinned_resume",
    "old_policy",
    "withdrawn_branch",
];
const REFUSED: [&str; 10] = [
    "wrong_actor",
    "old_term_write",
    "old_term_read",
    "stale_membership",
    "old_package",
    "withdrawn_branch",
    "old_policy",
    "erase_rewrite",
    "missing_majority",
    "changed_retry",
];
const POLICY_SUMS: [&str; 11] = [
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

fn policy_decisions(report: &Value, name: &str) -> Result<u64, GoalError> {
    let policy = object(&report["policy"], "policy")?;
    let mut decisions = 0u64;
    for phase in ["before", "shifted"] {
        let meter = object(&policy[phase], "policy phase")?;
        let eligible = number(&meter["eligible"], "policy eligible")?;
        let attempted = number(&meter["attempted"], "policy attempted")?;
        let withheld = number(&meter["withheld"], "policy withheld")?;
        let inferred = number(&meter["inferred"], "policy inferred")?;
        let fallbacks = number(&meter["rule_fallbacks"], "policy rule_fallbacks")?;
        let failed = number(&meter["failed_labels"], "policy failed_labels")?;
        if eligible != add(attempted, withheld, "policy eligible")?
            || eligible != add(inferred, fallbacks, "policy eligible")?
            || failed != 0
        {
            return Err(fail("incomplete policy counters"));
        }
        for key in POLICY_SUMS {
            number(&meter[key], key)?;
        }
        decisions = add(decisions, inferred, "policy inferred")?;
    }
    if (decisions > 0) != (name == "Learned")
        || policy["rolled_back"] != json!(name == "Learned")
        || !policy["after_shift"].is_boolean()
    {
        return Err(fail("learned action or rollback missing"));
    }
    Ok(decisions)
}

pub(super) struct Source<'a> {
    pub seed_config: &'a Value,
    pub files: &'a BTreeMap<String, String>,
}

pub(super) fn validate_arm(
    name: &'static str,
    report: &Value,
    seal: &Value,
    mixed: &Value,
    exams: &[Value],
    history: &[Value],
    source: &Source<'_>,
) -> Result<Value, GoalError> {
    let seed_config = source.seed_config;
    let files = source.files;
    if report["arm"] != json!(name) {
        return Err(fail(format!("wrong arm name for {name}")));
    }
    let seal_sha = text(&seal["sha256"], "seal sha256")?;
    let seal_bytes = number(&seal["bytes"], "seal bytes")?;
    let config = &seal["config"];
    let head = &seal["head"];
    if seal["schema"] != json!("qoredb-reference/backup-seal/v1")
        || !is_sha256(seal_sha)
        || config["domain"] != seed_config["domain"]
        || config["generation"] != json!(2)
        || config["design"] != seed_config["design"]
        || config["placement"] != seed_config["placement"]
        || head["slot"] != json!(FINAL)
        || head["policy"] != json!(78)
        || !is_sha256(text(&head["digest"], "head digest")?)
        || seal["stores"] != json!(12)
    {
        return Err(fail(format!("inconsistent seal lineage for {name}")));
    }
    if report["seal"] != json!(seal_sha)
        || report.get("config") != Some(config)
        || report.get("head") != Some(head)
        || report["backed_up"] != json!(seal_bytes)
    {
        return Err(fail(format!("inconsistent arm lineage or seal for {name}")));
    }
    let members = array(&seal["members"], "seal members")?;
    if members.len() != 3
        || members
            .iter()
            .any(|member| member["stores"].as_array().is_none_or(|s| s.len() != 4))
    {
        return Err(fail("wrong sealed store inventory"));
    }
    if report["outcomes"] != json!(files[&format!("{name}/history.json")])
        || report["results"] != json!(files[&format!("{name}/exams.json")])
    {
        return Err(fail(format!("outcome or result digest differs for {name}")));
    }
    if history.len() != FINAL as usize {
        return Err(fail("short reference history"));
    }
    let losses = array(&report["losses"], "losses")?;
    if losses.len() != 2 {
        return Err(fail("wrong loss count"));
    }
    for (offset, phase) in ["Accepted", "Applied"].iter().enumerate() {
        let claim = &losses[offset];
        if claim["position"] != json!(9 + offset)
            || claim["phase"] != json!(*phase)
            || claim["signal"] != json!(9)
            || claim["recovered"]["slot"] != json!(9 + offset)
            || claim["receipt"] != history[8 + offset]["receipt"]
            || claim["changed_rejected"] != json!(true)
        {
            return Err(fail("lost-ACK boundary not established"));
        }
    }
    if exams.len() != 49 {
        return Err(fail("wrong examination count"));
    }
    for exam in exams {
        for field in [
            "branch",
            "cut",
            "policy",
            "points",
            "ranges",
            "pages",
            "hits",
            "deliveries",
            "feed_pages",
        ] {
            number(&exam[field], field)?;
        }
        if !is_sha256(text(&exam["digest"], "exam digest")?) {
            return Err(fail("invalid examination digest"));
        }
    }
    let voters = array(&report["voters"], "voters")?;
    if voters.len() != 3
        || voters.iter().enumerate().any(|(member, voter)| {
            voter["snapshot"]["head"] != report["head"]
                || voter["snapshot"]["member"] != json!(member)
                || voter["publication"]["debt"] != json!(0)
                || voter["publication"]["durable"] != json!(FINAL)
        })
    {
        return Err(fail("inconsistent published heads"));
    }
    let projection = array(&report["projection"], "projection")?;
    let reopened = array(&report["reopened_projection"], "reopened_projection")?;
    if name == "Native" {
        if !projection.is_empty() || !reopened.is_empty() || report["checks"] != json!([]) {
            return Err(fail("native arm unexpectedly projected"));
        }
    } else if projection.len() != 3
        || reopened.len() != 3
        || projection[0]["active"]["format"] != json!(2)
        || report["checks"] != json!(PROJECTED_CHECKS)
    {
        return Err(fail(format!("renewal not exercised for {name}")));
    }
    let mut frames = 0u64;
    let mut moves = 0u64;
    let mut packs = 0u64;
    for catalog in projection {
        let retired = array(&catalog["retired"], "retired projections")?;
        for version in retired.iter().chain(std::iter::once(&catalog["active"])) {
            frames = add(
                frames,
                number(&version["frame_bytes"], "frame_bytes")?,
                "frames",
            )?;
            moves = add(moves, number(&version["moves"], "moves")?, "moves")?;
            packs = add(packs, number(&version["packs"], "packs")?, "packs")?;
        }
    }
    if name != "Native" && (moves == 0 || packs == 0) {
        return Err(fail("renewal did not move or pack"));
    }
    let decisions = policy_decisions(report, name)?;
    if report["refused"] != json!(REFUSED) || report["promoted_retries"] != json!(8) {
        return Err(fail("wrong refusal or retry set"));
    }
    let restored = object(&report["restored"], "restored")?;
    let regenerated = object(&restored["regenerated"], "regenerated")?;
    if restored["certified"] != json!(8)
        || restored["direct"] != json!(10)
        || restored["exams"] != json!(49)
        || regenerated["views"] != json!(27)
        || regenerated["points"] != json!(648)
        || regenerated["queries"] != json!(108)
        || array(&regenerated["deliveries"], "regenerated deliveries")?.len() != 3
        || array(&restored["voters"], "restored voters")?.len() != 3
    {
        return Err(fail("restore did not reproduce the expected evidence"));
    }
    number(&restored["restore_ns"], "restore_ns")?;
    number(&restored["restore_check_ns"], "restore_check_ns")?;
    let subscriber = object(&report["subscriber"], "subscriber")?;
    for field in ["results", "initial", "following", "pages"] {
        number(&subscriber[field], field)?;
    }
    let positions = array(&subscriber["positions"], "subscriber positions")?;
    if positions.is_empty() || positions.iter().any(|p| p.as_u64().is_none()) {
        return Err(fail("missing subscriber positions"));
    }
    let saved = text(&subscriber["saved_sha256"], "subscriber saved_sha256")?;
    if !is_sha256(saved) || saved != files[&format!("{name}/subscriber.json")] {
        return Err(fail("subscriber state digest changed"));
    }
    let resources = object(&report["resources"], "resources")?;
    if resources.get("energy_joules") != Some(&Value::Null) {
        return Err(fail(
            "energy was not measured by this reference and must be null",
        ));
    }
    for footprint in ["initial_authority", "authority", "projection"] {
        let entry = object(&resources[footprint], footprint)?;
        for field in ["files", "apparent", "allocated"] {
            number(&entry[field], field)?;
        }
    }
    for field in ["open_ns", "total_ns", "backup_ns"] {
        number(&resources[field], field)?;
    }
    for sample in ["start", "before_mixed", "after_mixed", "done"] {
        object(&resources[sample], sample)?;
    }
    let network = object(&report["network"], "network")?;
    for field in ["calls", "unavailable", "request_bytes", "reply_bytes"] {
        number(&network[field], field)?;
    }
    array(&report["transitions"], "transitions")?;
    let mixed_bill = bill(mixed)?;
    let observations = array(&report["observations"], "observations")?;
    if observations.is_empty() {
        return Err(fail("missing arm observations"));
    }
    Ok(json!({
        "arm": name,
        "mixed": mixed_bill,
        "projection_bytes": frames,
        "moves": moves,
        "packs": packs,
        "inferences": decisions,
        "backup_bytes": seal_bytes,
        "observations": exams.len(),
        "authority_bytes": resources["authority"]["allocated"],
    }))
}
