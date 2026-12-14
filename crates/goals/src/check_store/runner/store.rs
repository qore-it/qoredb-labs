//! Point, history, feed, replay and backup phases.

use std::collections::BTreeMap;
use std::fs;

use qoredb_goals::GoalError;
use serde_json::Value;

use super::super::compare;
use super::super::model::{self, Model, RecordedVersion, Selection};
use super::support::{self, IngestSummary};
use super::{Run, record_set};

const MAX_POINT_READS: usize = 64;
const FEED_ROWS: u64 = 3;
const MAX_PAGES: usize = 32;

pub(super) fn check_points(run: &mut Run<'_>, model: &Model, cut: u64) -> Result<(), GoalError> {
    let mut jobs: Vec<(String, Selection)> = Vec::new();
    for document in &run.plan.documents {
        jobs.push((document.label.clone(), Selection::Latest));
        jobs.push((document.label.clone(), Selection::Oldest));
    }
    let mut by_entity: BTreeMap<&str, Vec<&RecordedVersion>> = BTreeMap::new();
    for version in &model.versions {
        by_entity
            .entry(version.entity.as_str())
            .or_default()
            .push(version);
    }
    for versions in by_entity.values() {
        if versions.len() < 2 {
            continue;
        }
        jobs.push((versions[0].entity.clone(), Selection::Exact(versions[0].id)));
        jobs.push((
            versions[versions.len() - 1].entity.clone(),
            Selection::Exact(versions[versions.len() - 1].id),
        ));
        if let Some(epoch) = versions
            .iter()
            .filter_map(|version| version.event_time)
            .max()
        {
            jobs.push((versions[0].entity.clone(), Selection::EventTime(epoch)));
        }
    }
    jobs.truncate(MAX_POINT_READS);
    let root = support::path_string(&run.store)?;
    let mut problems = Vec::new();
    for (entity, selection) in &jobs {
        let expected = model::point(model, cut, entity, *selection)?;
        let args = vec![
            "point".into(),
            root.clone(),
            entity.clone(),
            format!("--selector={}", selection.canonical()),
            format!("--at={cut}"),
        ];
        match run.cmd(args) {
            Ok((value, _)) => {
                let want = expected
                    .as_ref()
                    .map(model::version_json)
                    .unwrap_or(Value::Null);
                if value != want {
                    problems.push(format!("{entity} {} differs", selection.canonical()));
                }
            }
            Err(error) => problems.push(format!("{entity} {}: {error}", selection.canonical())),
        }
    }
    record_set(
        run.session,
        "point.reads",
        "point",
        jobs.len(),
        &problems,
        &format!("reads at cut {cut}"),
    );
    Ok(())
}

pub(super) fn check_history(run: &mut Run<'_>, model: &Model, cut: u64) -> Result<(), GoalError> {
    let mut by_entity: BTreeMap<&str, u64> = BTreeMap::new();
    for version in &model.versions {
        *by_entity.entry(version.entity.as_str()).or_default() += 1;
    }
    let entities: Vec<&str> = by_entity.into_keys().collect();
    let root = support::path_string(&run.store)?;
    let mut problems = Vec::new();
    for entity in &entities {
        let expected: Vec<Value> = model::history(model, cut, entity)?
            .iter()
            .map(model::version_json)
            .collect();
        let args = vec![
            "history".into(),
            root.clone(),
            (*entity).to_string(),
            format!("--at={cut}"),
            "--rows=64".into(),
            "--envelope".into(),
        ];
        match run.cmd(args) {
            Ok((value, _)) => {
                let items = value
                    .get("items")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if items != expected || value.get("next") != Some(&Value::Null) {
                    problems.push(format!("{entity} history differs"));
                }
            }
            Err(error) => problems.push(format!("{entity} history: {error}")),
        }
    }
    record_set(
        run.session,
        "history.reads",
        "point",
        entities.len(),
        &problems,
        &format!("entities with history at cut {cut}"),
    );
    Ok(())
}

pub(super) fn check_feed(
    run: &mut Run<'_>,
    model: &Model,
    cut: u64,
    id: &str,
) -> Result<Vec<Value>, GoalError> {
    let root = support::path_string(&run.store)?;
    let mut after = None;
    let mut pages = 0usize;
    let mut items = Vec::new();
    let mut problems = Vec::new();
    loop {
        let mut args = vec![
            "feed".into(),
            root.clone(),
            format!("--at={cut}"),
            format!("--rows={FEED_ROWS}"),
            "--envelope".into(),
        ];
        if let Some(cursor) = after {
            args.push(format!("--after={cursor}"));
        }
        let value = match run.cmd(args) {
            Ok((value, _)) => value,
            Err(error) => {
                problems.push(format!("feed page {}: {error}", pages + 1));
                break;
            }
        };
        let page = match support::feed_page(&value) {
            Ok(page) => page,
            Err(error) => {
                problems.push(error);
                break;
            }
        };
        pages += 1;
        if page.items.is_empty() || page.items.len() > FEED_ROWS as usize {
            problems.push("empty or oversized feed page".into());
            break;
        }
        items.extend(page.items);
        if page.next != ((items.len() as u64) < cut).then_some(items.len() as u64) {
            problems.push("feed continuation does not name the next prefix".into());
            break;
        }
        match page.next {
            Some(next) => {
                after = Some(next);
            }
            None => break,
        }
        if pages >= MAX_PAGES {
            problems.push("feed exceeded the page cap".into());
            break;
        }
    }
    for (tx, item) in model.transactions.iter().zip(&items) {
        if *item != support::expected_transaction(model, tx, &run.store_id) {
            problems.push(format!(
                "feed transaction {} missing, changed or reordered",
                tx.sequence
            ));
        }
    }
    if items.len() != model.transactions.len() {
        problems.push(format!(
            "feed returned {} transactions, expected {}",
            items.len(),
            model.transactions.len()
        ));
    }
    record_set(
        run.session,
        id,
        "feed",
        model.transactions.len(),
        &problems,
        &format!("transactions at cut {cut} in {pages} pages"),
    );
    Ok(items)
}

pub(super) fn write_cut_document(run: &mut Run<'_>, cut: u64) -> Result<(), GoalError> {
    let root = support::path_string(&run.store)?;
    let (value, _) = match run.cmd(vec!["pin".into(), root, format!("--at={cut}")]) {
        Ok(result) => result,
        Err(error) => {
            run.session.fail("pin.cut", "store", error.to_string());
            return Err(error);
        }
    };
    let sequence = value.get("sequence").and_then(Value::as_u64);
    let expected_id = super::hex_id(&run.store_id);
    let ok = sequence == Some(cut) && value["store_id"].as_str() == Some(expected_id.as_str());
    fs::write(&run.cut_path, serde_json::to_vec(&value)?)?;
    run.session.record(
        "pin.cut",
        "store",
        ok,
        format!("cut document at {cut} written to generated scratch"),
    );
    if !ok {
        return Err(GoalError::Invalid(
            "pin did not return the requested cut".into(),
        ));
    }
    Ok(())
}

pub(super) fn retry(
    run: &mut Run<'_>,
    prefix: u64,
    full: u64,
    model: &Model,
) -> Result<(), GoalError> {
    let root = support::path_string(&run.store)?;
    let before = match run.cmd(vec!["status".into(), root.clone()]) {
        Ok((value, _)) => support::store_info(&value).map_err(GoalError::Invalid)?,
        Err(error) => {
            run.session
                .fail("feed.no_duplication", "store", error.to_string());
            return Err(error);
        }
    };
    let feed_before = check_feed(run, model, full, "feed.full")?;
    let digest_before = support::feed_digest(&feed_before)?;
    let input = run.prefix_input.clone();
    let summary = ingest_replay(run, &input, prefix, full)?;
    let after = match run.cmd(vec!["status".into(), root]) {
        Ok((value, _)) => support::store_info(&value).map_err(GoalError::Invalid)?,
        Err(error) => {
            run.session
                .fail("feed.no_duplication", "store", error.to_string());
            return Err(error);
        }
    };
    let feed_after = check_feed(run, model, full, "feed.retry")?;
    let digest_after = support::feed_digest(&feed_after)?;
    let ok = before.head == full
        && before.events == model.versions.len() as u64
        && before.logical_payload_bytes == logical_bytes(model)
        && before.head == after.head
        && before.events == after.events
        && before.logical_payload_bytes == after.logical_payload_bytes
        && before.stored_frame_bytes == after.stored_frame_bytes
        && digest_before == digest_after;
    run.session.record(
        "feed.no_duplication",
        "feed",
        ok,
        format!(
            "head {} events {} after replaying {prefix} requests ({} replayed)",
            after.head, after.events, summary.replayed
        ),
    );
    if !ok {
        return Err(GoalError::Invalid(
            "a request replay changed the store or its feed".into(),
        ));
    }
    Ok(())
}

fn ingest_replay(
    run: &mut Run<'_>,
    input: &std::path::Path,
    prefix: u64,
    full: u64,
) -> Result<IngestSummary, GoalError> {
    let args = vec![
        "ingest".into(),
        support::path_string(&run.store)?,
        support::path_string(input)?,
    ];
    let (value, _) = run.cmd(args)?;
    let summary = support::ingest_summary(&value).map_err(GoalError::Invalid)?;
    let ok = summary.committed == 0
        && summary.replayed == prefix
        && summary.failed == 0
        && summary.consistent
        && summary.complete
        && summary.head_after == full;
    run.session.record(
        "ingest.retry",
        "ingest",
        ok,
        format!(
            "committed {}, replayed {} (want {prefix}), failed {}, head {} (want {full})",
            summary.committed, summary.replayed, summary.failed, summary.head_after
        ),
    );
    if !ok {
        return Err(GoalError::Invalid(
            "replaying the prefix did not match the receipt set".into(),
        ));
    }
    Ok(summary)
}

fn logical_bytes(model: &Model) -> u64 {
    model
        .versions
        .iter()
        .filter_map(|v| v.operation.payload())
        .map(|s| s.len() as u64)
        .sum()
}

pub(super) fn audit(run: &mut Run<'_>, model: &Model, restored: bool) -> Result<(), GoalError> {
    let (name, root) = if restored {
        ("audit.restored", &run.restored)
    } else {
        ("audit.store", &run.store)
    };
    let (value, _) = run.cmd(vec![
        "audit".into(),
        support::path_string(root)?,
        "--rows=256".into(),
    ])?;
    let ok = value["cut"]["store_id"] == serde_json::json!(run.store_id)
        && value["cut"]["sequence"] == model.head
        && value["transactions"] == model.head
        && value["events"] == model.versions.len() as u64
        && value["logical_payload_bytes"] == logical_bytes(model)
        && value.get("next") == Some(&Value::Null);
    run.session.record(
        name,
        "store",
        ok,
        format!(
            "{} versions, {} live payload bytes",
            model.versions.len(),
            logical_bytes(model)
        ),
    );
    Ok(())
}

pub(super) fn backup(run: &mut Run<'_>, model: &Model) -> Result<(), GoalError> {
    use super::super::process::sha256_file;
    let root = support::path_string(&run.store)?;
    let package = support::path_string(&run.package)?;
    let restored = support::path_string(&run.restored)?;
    let (backup, _) = run.cmd(vec!["backup".into(), root, package.clone()])?;
    let (verify, _) = run.cmd(vec!["verify".into(), package.clone()])?;
    let (restore, _) = run.cmd(vec!["restore".into(), package, restored])?;
    let backup = support::backup_report(&backup).map_err(GoalError::Invalid)?;
    let verify = support::backup_report(&verify).map_err(GoalError::Invalid)?;
    let restore = support::backup_report(&restore).map_err(GoalError::Invalid)?;
    let expected = run.store_id;
    let store_ok = |store: &Value| {
        compare::parse_store_id(store.get("store_id").unwrap_or(&Value::Null)).ok()
            == Some(expected)
            && store.get("head").and_then(Value::as_u64) == Some(model.head)
            && store.get("events").and_then(Value::as_u64) == Some(model.versions.len() as u64)
            && store["logical_payload_bytes"] == logical_bytes(model)
            && store["stored_frame_bytes"].as_u64() == run.session.stored_frame_bytes
    };
    let original = sha256_file(&run.store.join("store.qdb"))?;
    let copy = sha256_file(&run.package.join("store.qdb"))?;
    let reopened = sha256_file(&run.restored.join("store.qdb"))?;
    let equal = backup == verify && verify == restore;
    let metadata_ok =
        store_ok(&backup.0) && backup.1 > 0 && backup.2 == original.0 && backup.1 == original.1;
    run.session.store_physical_bytes = Some(original.1);
    run.session.backup_physical_bytes = Some(copy.1);
    run.session.record(
        "backup",
        "backup",
        metadata_ok && original == copy,
        format!("{} file bytes, sha256 {}", copy.1, copy.0),
    );
    run.session.record(
        "verify",
        "backup",
        equal && metadata_ok,
        "package metadata and digest".into(),
    );
    run.session.record(
        "restore",
        "backup",
        equal && metadata_ok && reopened == original,
        "restored authority matches closed store".into(),
    );
    Ok(())
}
