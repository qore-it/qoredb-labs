use super::deploy::{read_regular, write_new};
use crate::{Cli, required};
use qoredb_goals::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
    convergence::upstream::study,
};
use serde_json::{Value, json};
use std::{fs, io::ErrorKind, path::Path};

const MAX_PLAN: u64 = 64 * 1024;
const MAX_REPORT: u64 = 4 * 1024 * 1024;
const PRICES_SCHEMA: &str = "qoredb-goals/finite-prices/v1";
const RECEIPT_SCHEMA: &str = "qoredb-goals/upstream-receipt/v1";

fn fail(message: impl Into<String>) -> GoalError {
    GoalError::Invalid(message.into())
}

fn read(cli: &Cli, flag: &str, max: u64, label: &str) -> Result<Vec<u8>, GoalError> {
    let raw = required(cli, flag)?;
    if raw.is_empty() {
        return Err(fail(format!("--{flag} must not be empty")));
    }
    read_regular(Path::new(raw), max, label)
}

fn check_pin(report: &[u8], pin: &str) -> Result<(), GoalError> {
    if !is_sha256(pin) || sha256_hex(report) != pin {
        return Err(fail("upstream report digest changed"));
    }
    Ok(())
}

fn validate_prices(bytes: &[u8]) -> Result<(), GoalError> {
    let value: Value =
        serde_json::from_slice(bytes).map_err(|error| fail(format!("prices: {error}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| fail("prices must be a JSON object"))?;
    if object.get("schema").and_then(Value::as_str) != Some(PRICES_SCHEMA)
        || object.get("qualification_evidence") != Some(&Value::Bool(false))
        || object.get("hardware_verified") != Some(&Value::Bool(false))
    {
        return Err(fail("prices must be an exact D063 finite-prices report"));
    }
    if serde_json::to_vec(&value)? != bytes {
        return Err(fail("prices must be a compact finite-prices report"));
    }
    Ok(())
}

fn fresh_out(path: &Path) -> Result<(), GoalError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(fail("--out must name a fresh report file")),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn receipt(out: &Value, plan: &[u8], prices: &[u8], digest: &str, verified: bool) -> Value {
    json!({
        "schema": RECEIPT_SCHEMA,
        "sha256": digest,
        "plan_sha256": sha256_hex(plan),
        "prices_sha256": sha256_hex(prices),
        "verified": verified,
        "qualification_evidence": false,
        "hardware_verified": false,
        "summary": out["summary"],
    })
}

fn inputs(cli: &Cli) -> Result<(Vec<u8>, Vec<u8>), GoalError> {
    let plan = read(cli, "plan", MAX_PLAN, "plan")?;
    let prices = read(cli, "prices", MAX_REPORT, "prices")?;
    validate_prices(&prices)?;
    Ok((plan, prices))
}

pub(super) fn execute(cli: &Cli) -> Result<Value, GoalError> {
    let (plan, prices) = inputs(cli)?;
    if cli.command == "verify-upstream" {
        let pin = required(cli, "sha256")?;
        let stored = read(cli, "report", MAX_REPORT, "report")?;
        check_pin(&stored, pin)?;
        let out = study(&plan, &prices)?;
        if stored != serde_json::to_vec(&out)? {
            return Err(fail("upstream study does not reproduce"));
        }
        return Ok(receipt(&out, &plan, &prices, pin, true));
    }
    if let Some(raw) = cli.flags.get("out") {
        if raw.is_empty() {
            return Err(fail("--out must not be empty"));
        }
        fresh_out(Path::new(raw))?;
    }
    let out = study(&plan, &prices)?;
    let bytes = serde_json::to_vec(&out)?;
    if bytes.len() as u64 > MAX_REPORT {
        return Err(fail("upstream report exceeds 4 MiB"));
    }
    let digest = sha256_hex(&bytes);
    if let Some(path) = cli.flags.get("out") {
        write_new(Path::new(path), &bytes)?;
        return Ok(receipt(&out, &plan, &prices, &digest, false));
    }
    if cli.json {
        return Ok(out);
    }
    Ok(receipt(&out, &plan, &prices, &digest, false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, os::unix::fs::symlink};

    fn cli(command: &str, flags: &[(&str, &str)]) -> Cli {
        Cli {
            command: command.to_string(),
            flags: flags
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            json: true,
        }
    }

    fn prices_bytes() -> Vec<u8> {
        serde_json::to_vec(&json!({
            "schema": PRICES_SCHEMA,
            "qualification_evidence": false,
            "hardware_verified": false,
            "plan": {},
            "summary": {},
        }))
        .unwrap()
    }

    #[test]
    fn input_limits_and_regular_file_checks() {
        let temp = tempfile::tempdir().unwrap();
        let plan = temp.path().join("plan.json");
        let exact = temp.path().join("exact.json");
        let over = temp.path().join("over.json");
        fs::write(&plan, b"{}").unwrap();
        fs::write(&exact, vec![b' '; MAX_PLAN as usize]).unwrap();
        fs::write(&over, vec![b' '; MAX_PLAN as usize + 1]).unwrap();

        let ok = cli("upstream-study", &[("plan", plan.to_str().unwrap())]);
        assert!(read(&ok, "plan", MAX_PLAN, "plan").is_ok());
        let exact_cli = cli("upstream-study", &[("plan", exact.to_str().unwrap())]);
        assert!(read(&exact_cli, "plan", MAX_PLAN, "plan").is_ok());
        let over_cli = cli("upstream-study", &[("plan", over.to_str().unwrap())]);
        assert!(read(&over_cli, "plan", MAX_PLAN, "plan").is_err());

        let report = temp.path().join("report.json");
        fs::write(&report, vec![b' '; MAX_REPORT as usize]).unwrap();
        let report_cli = cli("verify-upstream", &[("report", report.to_str().unwrap())]);
        assert!(read(&report_cli, "report", MAX_REPORT, "report").is_ok());
        fs::write(&report, vec![b' '; MAX_REPORT as usize + 1]).unwrap();
        assert!(read(&report_cli, "report", MAX_REPORT, "report").is_err());

        let link = temp.path().join("link.json");
        symlink(&plan, &link).unwrap();
        let linked = cli("upstream-study", &[("plan", link.to_str().unwrap())]);
        assert!(read(&linked, "plan", MAX_PLAN, "plan").is_err());
        let dir_cli = cli("upstream-study", &[("plan", temp.path().to_str().unwrap())]);
        assert!(read(&dir_cli, "plan", MAX_PLAN, "plan").is_err());
    }

    #[test]
    fn prices_require_exact_compact_d063_report() {
        let good = prices_bytes();
        assert!(validate_prices(&good).is_ok());

        let mut pretty = serde_json::from_slice::<Value>(&good).unwrap();
        pretty["plan"] = json!({"nested": true});
        let text = serde_json::to_vec_pretty(&pretty).unwrap();
        assert!(validate_prices(&text).is_err());

        for (field, value) in [
            ("schema", json!("other")),
            ("qualification_evidence", json!(true)),
            ("hardware_verified", json!(true)),
        ] {
            let mut bad = serde_json::from_slice::<Value>(&good).unwrap();
            bad[field] = value;
            assert!(validate_prices(&serde_json::to_vec(&bad).unwrap()).is_err());
        }
        assert!(validate_prices(b"[]").is_err());
    }

    #[test]
    fn pin_is_exact_and_checked_before_replay() {
        let report = prices_bytes();
        let digest = sha256_hex(&report);
        assert!(check_pin(&report, &digest).is_ok());
        assert!(check_pin(&report, &digest.to_uppercase()).is_err());
        assert!(check_pin(&report, &"0".repeat(64)).is_err());
        let mut changed = report.clone();
        changed.push(b' ');
        assert!(check_pin(&changed, &digest).is_err());

        let temp = tempfile::tempdir().unwrap();
        let plan = temp.path().join("plan.json");
        let prices = temp.path().join("prices.json");
        fs::write(&plan, b"{}").unwrap();
        fs::write(&prices, prices_bytes()).unwrap();
        let verify = cli(
            "verify-upstream",
            &[
                ("plan", plan.to_str().unwrap()),
                ("prices", prices.to_str().unwrap()),
                ("report", prices.to_str().unwrap()),
                ("sha256", &"0".repeat(64)),
            ],
        );
        let error = execute(&verify).unwrap_err().to_string();
        assert!(error.contains("digest changed"));
    }

    #[test]
    fn producer_out_requires_fresh_path_and_receipt_fields() {
        let temp = tempfile::tempdir().unwrap();
        let plan = temp.path().join("plan.json");
        let prices = temp.path().join("prices.json");
        let existing = temp.path().join("existing.json");
        fs::write(&plan, b"{}").unwrap();
        fs::write(&prices, prices_bytes()).unwrap();
        fs::write(&existing, b"keep").unwrap();
        let study = cli(
            "upstream-study",
            &[
                ("plan", plan.to_str().unwrap()),
                ("prices", prices.to_str().unwrap()),
                ("out", existing.to_str().unwrap()),
            ],
        );
        assert!(execute(&study).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");

        let link = temp.path().join("link.json");
        symlink(&existing, &link).unwrap();
        let linked = cli(
            "upstream-study",
            &[
                ("plan", plan.to_str().unwrap()),
                ("prices", prices.to_str().unwrap()),
                ("out", link.to_str().unwrap()),
            ],
        );
        assert!(execute(&linked).is_err());
        assert_eq!(fs::read(&existing).unwrap(), b"keep");

        let out = json!({"summary": {"moved": 1}, "other": true});
        let receipt = receipt(&out, b"plan", b"prices", "pin", true);
        assert_eq!(receipt["schema"], json!(RECEIPT_SCHEMA));
        assert_eq!(receipt["sha256"], json!("pin"));
        assert_eq!(receipt["plan_sha256"], json!(sha256_hex(b"plan")));
        assert_eq!(receipt["prices_sha256"], json!(sha256_hex(b"prices")));
        assert_eq!(receipt["verified"], json!(true));
        assert_eq!(receipt["qualification_evidence"], json!(false));
        assert_eq!(receipt["hardware_verified"], json!(false));
        assert_eq!(receipt["summary"], json!({"moved": 1}));
    }
}
