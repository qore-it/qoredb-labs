use super::super::super::{model, process, report::DeliveryRow};
use super::super::support;
use super::{Result, Run, ensure};
use qoredb_goals::{GoalError, canonical::sha256_hex};
use serde_json::{Value, json};
use std::time::Instant;

pub(super) fn range(run: &mut Run<'_>, root: &str, model: &model::Model) -> Result<()> {
    let expected = model::select(model, model.head, model::Selection::Latest)?
        .iter()
        .map(model::version_json)
        .collect::<Vec<_>>();
    let mut actual = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..=model.versions.len() {
        let mut args = vec![
            "range".into(),
            root.into(),
            "--rows=3".into(),
            "--examined=4".into(),
            "--envelope".into(),
            format!("--at={}", model.head),
        ];
        if let Some(cursor) = &after {
            args.push(format!("--after={cursor}"));
        }
        let (page, _) = run.cmd(args)?;
        let items = page["items"]
            .as_array()
            .ok_or_else(|| GoalError::Invalid("missing range rows".into()))?;
        let examined = support::u64_of(&page, "examined").map_err(GoalError::Invalid)?;
        ensure(
            items.len() <= 3 && (items.len() as u64..=4).contains(&examined),
            "range page exceeded budget",
        )?;
        actual.extend(items.iter().cloned());
        match page.get("next") {
            Some(Value::Null) => {
                return ensure(
                    actual == expected,
                    "range differs from visible live versions",
                );
            }
            Some(Value::String(next)) if after.as_ref().is_none_or(|prior| prior < next) => {
                after = Some(next.clone());
            }
            _ => return Err(GoalError::Invalid("range cursor did not advance".into())),
        }
    }
    Err(GoalError::Invalid("range did not terminate".into()))
}

pub(super) fn refused(run: &mut Run<'_>, args: Vec<String>, reason: &str) -> Result<()> {
    let timeout = run.timeout()?;
    let start = Instant::now();
    let result = process::run(run.binary, &args, timeout, 1);
    run.session.meter.record(start.elapsed().as_millis() as u64);
    let raw = result?;
    ensure(
        raw.stdout.is_empty() && raw.stderr.contains(reason),
        "wrong reason or data exposed on refusal",
    )
}

pub(super) fn status(
    run: &Run<'_>,
    value: &Value,
    name: &str,
    start: u64,
    ack: u64,
    pending: Option<u64>,
    head: u64,
) -> Result<()> {
    let expected = json!({
        "store_id":run.store_id,"name":name,"started_after":start,"acknowledged":ack,
        "pending_through":pending,"head":head,"lag":head-ack
    });
    ensure(
        *value == expected,
        "wrong checkpoint, lag or subscription identity",
    )
}

#[derive(Clone)]
pub(super) struct Batch {
    pub value: Value,
    pub token: String,
}

pub(super) fn poll(
    run: &mut Run<'_>,
    root: &str,
    name: &str,
    rows: usize,
    model: &model::Model,
    after: u64,
    through: u64,
) -> Result<Batch> {
    let mut args = vec![
        "poll".into(),
        root.into(),
        name.into(),
        format!("--rows={rows}"),
    ];
    let idle = after == through;
    if idle {
        args.push("--wait-ms=1".into());
    }
    let (value, _) = run.cmd(args)?;
    let items = model.transactions[after as usize..through as usize]
        .iter()
        .map(|tx| support::expected_transaction(model, tx, &run.store_id))
        .collect::<Vec<_>>();
    ensure(
        value["name"] == name
            && value["after"] == after
            && value["through"] == through
            && value["cut"] == json!({"store_id":run.store_id,"sequence":model.head})
            && value["items"].as_array() == Some(&items),
        "delivery differs from independent transaction replay",
    )?;
    let decoded_bytes = support::u64_of(&value, "decoded_bytes").map_err(GoalError::Invalid)?;
    let token = match value.get("token") {
        Some(Value::Null) if idle && decoded_bytes == 0 => String::new(),
        Some(Value::String(id))
            if !idle
                && id.len() == 64
                && id.bytes().all(|b| b.is_ascii_hexdigit())
                && decoded_bytes > 0 =>
        {
            id.clone()
        }
        _ => {
            return Err(GoalError::Invalid(
                "invalid page token or byte count".into(),
            ));
        }
    };
    let events = model.transactions[after as usize..through as usize]
        .iter()
        .map(|t| t.events.len())
        .sum();
    run.session.deliveries.push(DeliveryRow {
        name: name.into(),
        restored: std::path::Path::new(root) != run.store,
        cut: model.head,
        after,
        through,
        events,
        decoded_bytes,
        token_sha256: (!idle).then(|| sha256_hex(token.as_bytes())),
    });
    Ok(Batch { value, token })
}

pub(super) fn backup(
    run: &mut Run<'_>,
    root: &str,
    restored: &str,
    model: &model::Model,
) -> Result<()> {
    let work = std::path::Path::new(&run.session.work);
    let package = work.join("stream-backup");
    let path = support::path_string(&package)?;
    let (saved, _) = run.cmd(vec!["backup".into(), root.into(), path.clone()])?;
    let (verified, _) = run.cmd(vec!["verify".into(), path.clone()])?;
    let (copied, _) = run.cmd(vec!["restore".into(), path, restored.into()])?;
    let expected = process::sha256_file(&run.store.join("store.qdb"))?;
    let payload: u64 = model
        .versions
        .iter()
        .filter_map(|v| v.operation.payload())
        .map(|s| s.len() as u64)
        .sum();
    let info = support::store_info(&saved["store"]).map_err(GoalError::Invalid)?;
    ensure(
        saved == verified
            && verified == copied
            && saved["sha256"] == expected.0
            && saved["physical_bytes"] == expected.1
            && info.head == model.head
            && info.events == model.versions.len() as u64
            && info.logical_payload_bytes == payload
            && process::sha256_file(&package.join("store.qdb"))? == expected
            && process::sha256_file(&std::path::Path::new(restored).join("store.qdb"))? == expected,
        "subscription backup or accounting mismatch",
    )?;
    run.session.store_logical_bytes = Some(payload);
    run.session.stored_frame_bytes = Some(info.stored_frame_bytes);
    run.session.store_physical_bytes = Some(expected.1);
    run.session.backup_physical_bytes = Some(expected.1);
    Ok(())
}
