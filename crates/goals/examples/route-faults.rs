//! Re-pin altered projection reports in a private directory, leaving all source files alone.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn main() -> Result<()> {
    let args = env::args()
        .skip(1)
        .filter(|a| a != "--json")
        .collect::<Vec<_>>();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-routes FLAGS".into());
    };
    if command != "verify-routes" || !rest.len().is_multiple_of(2) {
        return Err("invalid arguments".into());
    }
    let mut flags = BTreeMap::new();
    for [key, val] in rest.as_chunks::<2>().0 {
        if flags.insert(key.as_str(), val.as_str()).is_some() {
            return Err("duplicate flag".into());
        }
    }
    let pin = flags.remove("--sha256").ok_or("missing report pin")?;
    let path = Path::new(flags.remove("--work").ok_or("missing trial")?).join("report.json");
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 4 << 20 {
        return Err("invalid report".into());
    }
    let bytes = fs::read(path)?;
    if sha256_hex(&bytes) != pin {
        return Err("different report".into());
    }
    let tmp = tempfile::tempdir()?;
    let run = |raw: &[u8]| -> Result<Output> {
        fs::write(tmp.path().join("report.json"), raw)?;
        let mut cmd = Command::new(checker);
        cmd.args([command, "--json", "--work"])
            .arg(tmp.path())
            .args(["--sha256", &sha256_hex(raw)]);
        for (key, val) in &flags {
            cmd.args([key, val]);
        }
        Ok(cmd.output()?)
    };
    let before = run(&bytes)?;
    if !before.status.success() {
        return Err(String::from_utf8(before.stderr)?.into());
    }
    let receipt: Value = serde_json::from_slice(&before.stdout)?;
    if receipt["verified"] != true || receipt["report_sha256"] != pin {
        return Err("unexpected clean result".into());
    }
    let trial: Value = serde_json::from_slice(&bytes)?;
    let mut cases = vec![];
    let reject = |field: &str, why: &str, altered: Value| -> Result<Value> {
        let mut doc = trial.clone();
        let dst = doc
            .pointer_mut(field)
            .ok_or_else(|| format!("missing {field}"))?;
        if *dst == altered {
            return Err(format!("no change to {field}").into());
        }
        *dst = altered;
        let result = run(&serde_json::to_vec(&doc)?)?;
        let stderr = String::from_utf8(result.stderr)?;
        if result.status.code() != Some(1)
            || !result.stdout.is_empty()
            || !stderr.contains(why)
            || stderr.contains("panicked")
        {
            return Err(format!("wrong refusal for {field}: {} {stderr}", result.status).into());
        }
        Ok(json!({"field":field,"reason":stderr.trim()}))
    };
    for (field, why, val) in [
        (
            "/qualification",
            "wrong route experiment",
            json!("promoted"),
        ),
        ("/indexes", "wrong route experiment", json!([])),
        ("/device/layers/0/logical", "sector device", json!(4096)),
        (
            "/sector_sha256",
            "evidence digest changed",
            json!("0".repeat(64)),
        ),
        (
            "/indexes/0/root_sha256",
            "route schedule",
            json!("0".repeat(64)),
        ),
        ("/indexes/1/missing", "route schedule", json!(0)),
        ("/indexes/0/k", "route schedule", json!(3)),
        ("/indexes/0/folded", "route projection", json!(false)),
        ("/indexes/0/elapsed_ns", "route acquisition", json!(0)),
        ("/indexes/0/alignment/2", "route acquisition", json!(4096)),
        ("/indexes/0/passes/0/width", "route schedule", json!(513)),
        ("/indexes/0/passes/0/read_ns", "route timing", json!(0)),
        ("/indexes/0/passes/0/hits", "route answers", json!(0)),
        (
            "/indexes/0/passes/0/answers_sha256",
            "route answers",
            json!("0".repeat(64)),
        ),
        ("/indexes/0/passes/0/routes", "route charge", json!(1)),
        ("/indexes/1/passes/0/data/0", "route charge", json!(1)),
        (
            "/indexes/0/passes/0/after/task_bytes",
            "sector counter",
            json!(0),
        ),
        (
            "/indexes/0/passes/0/after/layers/0/sectors",
            "sector counter",
            json!(0),
        ),
    ] {
        cases.push(reject(field, why, val)?);
    }
    for pos in [0, 73, 75, 79, 80, 92, 195] {
        let field = format!("/indexes/6/description/{pos}");
        let v = trial
            .pointer(&field)
            .and_then(Value::as_u64)
            .ok_or("missing Guarded coordinate")?;
        cases.push(reject(&field, "route projection", json!(v ^ 1))?);
    }
    let after = run(&bytes)?;
    if !after.status.success() || after.stdout != before.stdout {
        return Err("receipt changed on restoration".into());
    }
    tmp.close()?;
    println!(
        "{}",
        json!({"rejected":cases.len(),"restored":true,"fields":cases,"report_sha256":pin,
        "receipt_sha256":sha256_hex(&after.stdout)})
    );
    Ok(())
}
