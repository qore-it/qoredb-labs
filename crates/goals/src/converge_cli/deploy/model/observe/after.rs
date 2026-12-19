use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::collections::BTreeMap;

use super::super::super::evidence::{EvidenceBundle, array, number, text};
use super::{Obs, metric};

pub(super) fn run(row: &Value, bundle: &EvidenceBundle) -> Result<Obs, GoalError> {
    let index_loss_branches = if row["index_loss"].is_null() {
        0
    } else {
        array(&row["index_loss"], "index_loss")?.len() as u64
    };
    let mut metrics = BTreeMap::new();
    metric(
        &mut metrics,
        "positions",
        number(&row["positions"], "verified positions")?,
    );
    metric(
        &mut metrics,
        "exams",
        number(&row["exams"], "verified exams")?,
    );
    metric(
        &mut metrics,
        "retry",
        number(&row["retry"], "verified retry")?,
    );
    metric(&mut metrics, "index_loss_branches", index_loss_branches);
    let mut flags = BTreeMap::new();
    flags.insert("index_loss_is_null".into(), row["index_loss"].is_null());
    let mut digests = BTreeMap::new();
    digests.insert("history".into(), bundle.history.clone());
    digests.insert(
        "seal".into(),
        text(&row["seal"], "verified seal")?.to_string(),
    );
    digests.insert(
        "screen_sha256".into(),
        text(&row["screen_sha256"], "screen_sha256")?.to_string(),
    );
    let mut value = row.clone();
    if let Some(map) = value.as_object_mut() {
        map.insert("history".into(), json!(bundle.history));
    }
    Ok(Obs {
        value,
        metrics,
        flags,
        digests,
    })
}
