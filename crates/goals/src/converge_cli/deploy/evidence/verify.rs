use qoredb_goals::GoalError;
use qoredb_goals::canonical::is_sha256;
use serde_json::{Value, json};

use super::super::ARMS;
use super::{EvidenceBundle, array, exact_keys, fail, number, text};

pub(super) fn validate(verify: &Value, bundle: &EvidenceBundle) -> Result<(), GoalError> {
    exact_keys(
        verify,
        &[
            "history",
            "ok",
            "qualification_evidence",
            "restored",
            "sha256",
        ],
        "verify result",
    )?;
    if verify["ok"] != json!(true)
        || verify["qualification_evidence"] != json!(false)
        || verify["sha256"] != json!(bundle.evidence_sha)
        || verify["history"] != json!(bundle.history)
    {
        return Err(fail("reference verify did not validate the pinned history"));
    }
    let restored = array(&verify["restored"], "verify restored")?;
    if restored.len() != 3 {
        return Err(fail("verify did not restore exactly three arms"));
    }
    for (index, row) in restored.iter().enumerate() {
        let name = ARMS[index];
        exact_keys(
            row,
            &[
                "exams",
                "index_loss",
                "name",
                "positions",
                "retry",
                "screen_sha256",
                "seal",
            ],
            "restored arm",
        )?;
        let arm = &bundle.arms[index];
        if row["name"] != json!(name)
            || row["positions"] != bundle.inventory["positions"]
            || row["exams"] != json!(arm.exams.len())
            || row["retry"] != json!(10)
            || row["seal"] != arm.report["seal"]
            || !is_sha256(text(&row["screen_sha256"], "screen_sha256")?)
        {
            return Err(fail(format!("verified restore differs for {name}")));
        }
        if name == "Native" {
            if !row["index_loss"].is_null() {
                return Err(fail("native arm has unexpected index-loss repair"));
            }
            continue;
        }
        let losses = array(&row["index_loss"], "index_loss")?;
        if losses.len() != 3 {
            return Err(fail("verify did not challenge three saved branches"));
        }
        let projection = array(&arm.report["projection"], "projection")?;
        for (branch, loss) in losses.iter().enumerate() {
            exact_keys(
                loss,
                &[
                    "branch",
                    "cuts",
                    "forged_refused",
                    "from",
                    "missing_refused",
                    "old_refused",
                    "to",
                ],
                "index repair",
            )?;
            let selected = projection[branch]["selected"]["generation"].as_u64();
            let from = number(&loss["from"], "repair from")?;
            let to = number(&loss["to"], "repair to")?;
            let cuts = array(&loss["cuts"], "repair cuts")?;
            if loss["branch"] != json!(branch)
                || selected != Some(from)
                || to <= from
                || cuts.len() != 2
                || cuts.iter().any(|cut| cut.as_u64().is_none())
                || loss["missing_refused"] != json!(true)
                || loss["old_refused"] != json!(true)
                || loss["forged_refused"] != json!(true)
            {
                return Err(fail("invalid branch index repair evidence"));
            }
        }
    }
    Ok(())
}
