//! Prefix 020 stripe gate: real dispatch-to-check cost of `k` persistent stripe
//! paths over generated 100,000-byte bulk bodies, plus independent
//! re-verification of an emitted gate file without remeasuring anything.

#[path = "prefix-gate/controls.rs"]
mod controls;
#[path = "prefix-gate/model.rs"]
mod model;
#[path = "prefix-gate/workers.rs"]
mod workers;

use model::*;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    env,
    error::Error,
    ffi::OsString,
    fs,
    sync::Arc,
    time::{Duration, Instant},
};
use workers::Pool;

const PLAN: &[u8] = include_bytes!("../../../../docs/research/prefix-plan.json");
const EXTENSION: &[u8] = include_bytes!("../../../../docs/research/prefix-stripes.md");
/// `prefix-protocol.md` pins this digest for `prefix-plan.json`.
const PLAN_SHA256: &str = "5ba6b9702c462692dd621211b69438aff5b6d606bf0682b3387ab6c193ff246c";
const SCHEMA: &str = "qoredb-prefix/gate/v1";
const USAGE: &str = "usage: prefix-gate | prefix-gate verify GATE_FILE";
const HEADER: [&str; 12] = [
    "schema",
    "plan_sha256",
    "extension_sha256",
    "qualification_evidence",
    "boundary_ns",
    "body_bytes",
    "owners",
    "widths",
    "generations",
    "warmup_generation",
    "rows",
    "controls",
];
const ROW_FIELDS: [&str; 15] = [
    "k",
    "generation",
    "position",
    "slot",
    "warmup",
    "stripe_len",
    "receipt_count",
    "receipt_bytes",
    "body_sha256",
    "expectations_sha256",
    "receipts_sha256",
    "issue_ns",
    "dispatch_ns",
    "owners_ns",
    "worker_sum_ns",
];

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn nanos(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX)
}

fn row(
    scope: Scope,
    trusted: &[u8],
    expected: &[Digest32],
    received: &[Digest32],
    owners_ns: &[u64],
    issue_ns: u64,
    dispatch_ns: u64,
) -> Value {
    let worker_sum_ns = owners_ns.iter().copied().fold(0u64, u64::saturating_add);
    json!({
        "k": scope.k,
        "generation": scope.generation,
        "position": scope.position,
        "slot": scope.position - 4 * scope.generation,
        "warmup": scope.generation == 0,
        "stripe_len": BODY_LEN / scope.k as usize,
        "receipt_count": expected.len(),
        "receipt_bytes": 32 * received.len(),
        "body_sha256": body_digest(trusted),
        "expectations_sha256": receipts_digest(expected),
        "receipts_sha256": receipts_digest(received),
        "issue_ns": issue_ns,
        "dispatch_ns": dispatch_ns,
        "owners_ns": owners_ns,
        "worker_sum_ns": worker_sum_ns,
    })
}

fn measure(pool: &Pool, trusted: &[u8], scope: Scope) -> Result<Value> {
    let issue = Instant::now();
    let expected = expect(scope, trusted);
    let issue_ns = nanos(issue.elapsed());
    let dispatch = Instant::now();
    let sample = pool
        .dispatch(scope)
        .map_err(|error| format!("k={} generation={}: {error}", scope.k, scope.generation))?;
    authenticate(&expected, &sample.arrivals).map_err(|reject| {
        format!(
            "k={} generation={}: receipts {} at slot {}",
            scope.k,
            scope.generation,
            reject.code(),
            reject.slot()
        )
    })?;
    let dispatch_ns = nanos(dispatch.elapsed());
    let received: Vec<Digest32> = sample
        .arrivals
        .iter()
        .map(|delivery| delivery.receipt)
        .collect();
    Ok(row(
        scope,
        trusted,
        &expected,
        &received,
        &sample.owners_ns,
        issue_ns,
        dispatch_ns,
    ))
}

fn document(rows: Vec<Value>, controls: Vec<Value>) -> Value {
    json!({
        "schema": SCHEMA,
        "plan_sha256": sha256_hex(PLAN),
        "extension_sha256": sha256_hex(EXTENSION),
        "qualification_evidence": false,
        "boundary_ns": BOUNDARY_NS,
        "body_bytes": BODY_LEN,
        "owners": OWNERS,
        "widths": WIDTHS,
        "generations": GENERATIONS,
        "warmup_generation": 0,
        "rows": rows,
        "controls": controls,
    })
}

fn gate() -> Result<()> {
    if sha256_hex(PLAN) != PLAN_SHA256 {
        return Err("frozen prefix plan does not match its documented digest".into());
    }
    let trusted: Vec<Vec<u8>> = (0..GENERATIONS).map(body).collect();
    let owners = [Arc::new(trusted.clone()), Arc::new(trusted.clone())];
    let pool = Pool::new(owners);
    let mut rows = Vec::with_capacity(GENERATIONS as usize * WIDTHS.len());
    for scope in schedule() {
        rows.push(measure(&pool, &trusted[scope.generation as usize], scope)?);
    }
    drop(pool);
    println!("{}", document(rows, controls::matrix()?));
    Ok(())
}

fn verify_entry(args: &[OsString]) -> Result<()> {
    let [command, file] = args else {
        return Err(USAGE.into());
    };
    if command.to_str() != Some("verify") {
        return Err(USAGE.into());
    }
    let raw = fs::read(file).map_err(|error| format!("cannot read gate file: {error}"))?;
    let gate: Value =
        serde_json::from_slice(&raw).map_err(|error| format!("unreadable gate JSON: {error}"))?;
    println!("{}", verify_document(&raw, &gate)?);
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    match args.len() {
        0 => gate(),
        2 => verify_entry(&args),
        _ => Err(USAGE.into()),
    }
}

fn counter(row: &Value, index: usize, key: &str) -> Result<u64> {
    row[key]
        .as_u64()
        .ok_or_else(|| format!("row {index}: {key} is not a non-negative counter").into())
}

fn check_row(index: usize, row: &Value, scope: Scope, slot: u32, trusted: &[u8]) -> Result<()> {
    let k = scope.k as usize;
    let object = row
        .as_object()
        .ok_or_else(|| format!("row {index}: not an object"))?;
    if object.len() != ROW_FIELDS.len() || ROW_FIELDS.iter().any(|key| !object.contains_key(*key)) {
        return Err(format!("row {index}: fields changed").into());
    }
    if counter(row, index, "k")? != u64::from(scope.k)
        || counter(row, index, "generation")? != u64::from(scope.generation)
        || counter(row, index, "position")? != u64::from(scope.position)
        || counter(row, index, "slot")? != u64::from(slot)
        || counter(row, index, "stripe_len")? != (BODY_LEN / k) as u64
        || counter(row, index, "receipt_count")? != (OWNERS * k) as u64
        || counter(row, index, "receipt_bytes")? != (32 * OWNERS * k) as u64
        || row["warmup"] != (scope.generation == 0)
    {
        return Err(format!("row {index}: shape does not follow the frozen schedule").into());
    }
    if row["body_sha256"] != body_digest(trusted) {
        return Err(format!("row {index}: generated body digest changed").into());
    }
    let expected = expect(scope, trusted);
    if row["expectations_sha256"] != receipts_digest(&expected) {
        return Err(format!("row {index}: issuer expectation digest changed").into());
    }
    let returned: Vec<Digest32> = (0..OWNERS * k)
        .map(|position| receipt(scope, position / k, position % k, trusted))
        .collect();
    if receipts_digest(&returned) != receipts_digest(&expected) {
        return Err(format!("row {index}: issuer and owner receipts disagree").into());
    }
    if row["receipts_sha256"] != receipts_digest(&returned) {
        return Err(format!("row {index}: returned receipt digest changed").into());
    }
    let arrivals: Vec<Delivery> = returned
        .iter()
        .enumerate()
        .map(|(position, value)| Delivery {
            slot: position as u32,
            receipt: *value,
        })
        .collect();
    authenticate(&expected, &arrivals).map_err(|reject| {
        format!(
            "row {index}: returned receipts {} at slot {}",
            reject.code(),
            reject.slot()
        )
    })?;
    let owners_ns = row["owners_ns"]
        .as_array()
        .ok_or_else(|| format!("row {index}: owners_ns is not a list"))?;
    if owners_ns.len() != OWNERS * k {
        return Err(format!("row {index}: expected {} owner samples", OWNERS * k).into());
    }
    let mut sum = 0u64;
    let mut longest = 0u64;
    for value in owners_ns {
        let sample = value
            .as_u64()
            .filter(|sample| *sample > 0)
            .ok_or_else(|| format!("row {index}: empty owner sample"))?;
        sum = sum.saturating_add(sample);
        longest = longest.max(sample);
    }
    if counter(row, index, "worker_sum_ns")? != sum {
        return Err(format!("row {index}: summed owner work changed").into());
    }
    if counter(row, index, "dispatch_ns")? < longest {
        return Err(format!("row {index}: dispatch interval misses the longest worker").into());
    }
    if counter(row, index, "issue_ns")? == 0 {
        return Err(format!("row {index}: issuer work was not timed").into());
    }
    Ok(())
}

fn verify_document(raw: &[u8], gate: &Value) -> Result<Value> {
    let object = gate.as_object().ok_or("gate file is not a JSON object")?;
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    let mut expected_keys = HEADER.to_vec();
    expected_keys.sort_unstable();
    if keys != expected_keys {
        return Err("gate header fields changed".into());
    }
    let plan = sha256_hex(PLAN);
    let extension = sha256_hex(EXTENSION);
    if gate["schema"] != SCHEMA
        || gate["plan_sha256"] != plan
        || plan != PLAN_SHA256
        || gate["extension_sha256"] != extension
        || gate["qualification_evidence"] != false
        || gate["boundary_ns"].as_u64() != Some(BOUNDARY_NS)
        || gate["body_bytes"].as_u64() != Some(BODY_LEN as u64)
        || gate["owners"].as_u64() != Some(OWNERS as u64)
        || gate["widths"] != json!(WIDTHS)
        || gate["generations"].as_u64() != Some(u64::from(GENERATIONS))
        || gate["warmup_generation"].as_u64() != Some(0)
    {
        return Err("gate header does not bind the frozen plan and extension".into());
    }
    let recomputed = controls::matrix()?;
    let controls = gate["controls"]
        .as_array()
        .ok_or("gate controls are missing")?;
    if controls != &recomputed {
        return Err("controls disagree with the frozen control matrix".into());
    }
    let rows = gate["rows"].as_array().ok_or("gate rows are missing")?;
    let expected_rows = GENERATIONS as usize * WIDTHS.len();
    if rows.len() != expected_rows {
        return Err(format!("expected {expected_rows} rows, found {}", rows.len()).into());
    }
    let bodies: Vec<Vec<u8>> = (0..GENERATIONS).map(body).collect();
    let mut timed = 0usize;
    for (index, sample) in rows.iter().enumerate() {
        let generation = (index / WIDTHS.len()) as u32;
        let slot = (index % WIDTHS.len()) as u32;
        let scope = Scope {
            k: width(generation, slot) as u32,
            generation,
            position: position(generation, slot),
        };
        check_row(index, sample, scope, slot, &bodies[generation as usize])?;
        timed += usize::from(generation != 0);
    }
    Ok(json!({
        "schema": "qoredb-prefix/verify/v1",
        "gate_sha256": sha256_hex(raw),
        "plan_sha256": plan,
        "extension_sha256": extension,
        "rows": rows.len(),
        "timed": timed,
        "controls": controls.len(),
        "verdict": "verified",
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fabricated(scope: Scope, trusted: &[u8]) -> Value {
        let expected = expect(scope, trusted);
        let k = scope.k as usize;
        let received: Vec<Digest32> = (0..OWNERS * k)
            .map(|position| receipt(scope, position / k, position % k, trusted))
            .collect();
        let owners_ns = vec![1_000u64; OWNERS * k];
        row(
            scope, trusted, &expected, &received, &owners_ns, 5_000, 9_000,
        )
    }

    fn emitted() -> Value {
        let bodies: Vec<Vec<u8>> = (0..GENERATIONS).map(body).collect();
        let rows: Vec<Value> = schedule()
            .map(|scope| fabricated(scope, &bodies[scope.generation as usize]))
            .collect();
        document(rows, controls::matrix().unwrap())
    }

    fn reject(value: &Value) -> bool {
        let raw = serde_json::to_vec(value).unwrap();
        verify_document(&raw, value).is_err()
    }

    #[test]
    fn emitted_document_verifies_from_scratch() {
        let value = emitted();
        let raw = serde_json::to_vec(&value).unwrap();
        let summary = verify_document(&raw, &value).unwrap();
        assert_eq!(summary["rows"].as_u64(), Some(128));
        assert_eq!(summary["timed"].as_u64(), Some(124));
        assert_eq!(summary["controls"].as_u64(), Some(56));
        assert_eq!(summary["verdict"], "verified");
        assert!(raw.len() > 64 * 1024 && raw.len() < 1024 * 1024);
    }

    #[test]
    fn changed_evidence_and_arguments_are_rejected() {
        let value = emitted();
        let mut cases = vec![];
        let mut wrong_body = value.clone();
        wrong_body["rows"][5]["body_sha256"] = json!("0".repeat(64));
        cases.push(wrong_body);
        let mut swapped = value.clone();
        swapped["rows"].as_array_mut().unwrap().swap(0, 1);
        cases.push(swapped);
        let mut short_samples = value.clone();
        short_samples["rows"][7]["owners_ns"] = json!([1]);
        cases.push(short_samples);
        let mut wrong_sum = value.clone();
        wrong_sum["rows"][2]["worker_sum_ns"] = json!(1);
        cases.push(wrong_sum);
        let mut fast_dispatch = value.clone();
        fast_dispatch["rows"][9]["dispatch_ns"] = json!(1);
        cases.push(fast_dispatch);
        let mut unqualified = value.clone();
        unqualified["qualification_evidence"] = json!(true);
        cases.push(unqualified);
        let mut edited_control = value.clone();
        edited_control["controls"][0]["observed"] = json!("rejected");
        cases.push(edited_control);
        let mut missing_row = value.clone();
        missing_row["rows"].as_array_mut().unwrap().pop();
        cases.push(missing_row);
        for (index, case) in cases.iter().enumerate() {
            assert!(reject(case), "case {index} was accepted");
        }
    }

    #[test]
    fn written_gate_file_verifies_through_the_cli_path() {
        let scratch = PathBuf::from("/tmp/opencode/qoredb-prefix-020.MrbGm4/gate-pilot");
        fs::create_dir_all(&scratch).unwrap();
        let dir = tempfile::tempdir_in(&scratch).unwrap();
        let path = dir.path().join("gate.json");
        fs::write(&path, serde_json::to_vec(&emitted()).unwrap()).unwrap();
        let verify = OsString::from("verify");
        assert!(verify_entry(&[verify.clone(), path.clone().into_os_string()]).is_ok());
        assert!(verify_entry(std::slice::from_ref(&verify)).is_err());
        assert!(verify_entry(&[OsString::from("audit"), path.clone().into_os_string()]).is_err());
        assert!(
            verify_entry(&[
                verify.clone(),
                dir.path().join("missing.json").into_os_string()
            ])
            .is_err()
        );
        assert!(verify_entry(&[]).is_err());
        assert!(verify_entry(&[verify, path.into_os_string(), OsString::from("extra")]).is_err());
        assert!(verify_document(b"{}", &json!({"schema": "wrong"})).is_err());
    }
}
