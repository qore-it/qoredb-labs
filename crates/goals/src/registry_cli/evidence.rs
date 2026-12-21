use super::*;
use qoredb_goals::{AssessmentOutcome, registry::Action, release::PROFILE};
use serde_json::Value;

const MANIFEST: &str = "qoredb-goals/release-bundle/v2";
const REVIEW: &str = "qoredb-goals/release-review/v2";

/// Cross-check known metadata; private operator documents can only be bound by digest.
pub(super) fn validate(
    event: &Event,
    raw: &[u8],
    sources: &Path,
    history: &Path,
    previous: &str,
) -> Result<&'static str> {
    let doc = match serde_json::from_slice::<Value>(raw) {
        Ok(doc) => doc,
        Err(e) if raw.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{') => {
            return Err(e.into());
        }
        Err(_) => return Ok("external_pin_only"),
    };
    let schema = doc["schema"].as_str().unwrap_or("");
    if !["qoredb-goals/", "qoredb-labs/", "qoredb/production-"]
        .iter()
        .any(|p| schema.starts_with(p))
    {
        return Ok("external_pin_only");
    }
    let p = registry::lookup(sources, &event.source_sha256)?;
    if doc["profile"] != PROFILE
        || doc["source_sha256"] != event.source_sha256
        || doc["source_name"] != p.name
        || doc["source"] != json!(p.source)
        || doc["revision"] != p.source.revision
        || doc["binary_bytes"].as_u64().is_none_or(|n| n == 0)
        || doc["binary_included"] != false
        || doc["qualification_evidence"] != false
        || doc["production_approved"] != false
        || doc["deployment_authorized"] != false
    {
        return Err(GoalError::Invalid(
            "evidence is not a matching source-bound v2 record".into(),
        ));
    }
    match (&event.action, schema) {
        (Action::Built { binary_sha256, .. }, MANIFEST)
            if doc["release_id"] == event.release
                && doc["version"] == p.source.version
                && doc["binary_sha256"] == *binary_sha256
                && doc["files"].as_object().is_some_and(|files| {
                    files.contains_key("REVIEW.md") && !files.contains_key("qoredb")
                }) =>
        {
            Ok("manifest_binding")
        }
        (Action::Reviewed { outcome }, REVIEW) => {
            let view = registry::inspect(sources, Some(history), None, None)?;
            if view.events.is_none_or(|events| events.head != previous) {
                return Err(GoalError::Invalid("review history head mismatch".into()));
            }
            let state = view
                .production
                .ok_or_else(|| GoalError::Invalid("missing production history".into()))?;
            let release = state
                .releases
                .get(&event.release)
                .ok_or_else(|| GoalError::Invalid("no recorded build for review".into()))?;
            let eligible = *outcome == AssessmentOutcome::EligibleForReview;
            if doc["candidate"] != event.release
                || doc["manifest_sha256"] != release.build_evidence_sha256
                || doc["binary_sha256"] != release.binary_sha256
                || doc["verified_bundle"] != true
                || doc["review"]["outcome"] != json!(outcome)
                || doc["eligible_for_owner_review"] != eligible
                || doc["review"]["blockers"]
                    .as_array()
                    .is_none_or(|b| b.is_empty() != eligible)
                || (eligible && !has_field_review(&doc))
            {
                return Err(GoalError::Invalid(
                    "review disagrees with the recorded build or outcome".into(),
                ));
            }
            Ok("review_binding")
        }
        _ => Err(GoalError::Invalid(
            "expected a matching v2 manifest for built or review report for reviewed".into(),
        )),
    }
}

fn has_field_review(doc: &Value) -> bool {
    doc["store"]["passed"] == true
        && doc["performance"]["passed"] == true
        && doc["review"]["missing_logical_bytes"] == 0
        && doc["review"]["assessment"]["outcome"] == "eligible_for_review"
        && doc["evidence_sha256"].as_str().is_some_and(is_sha256)
        && doc["drill"]["binary_sha256"] == doc["binary_sha256"]
        && doc["target_logical_bytes"].as_u64().is_some_and(|target| {
            target > 0
                && doc["drill"]["logical_payload_bytes"]
                    .as_u64()
                    .is_some_and(|n| n >= target)
        })
}

#[cfg(test)]
mod tests;
