use super::*;
use crate::order_check::finite as anchor;
use qoredb_goals::convergence::finite::{self, evidence::Inputs};

fn fail(s: &str) -> GoalError {
    GoalError::Invalid(s.to_owned())
}

fn save(cli: &Cli, bytes: &[u8]) -> Result<(), GoalError> {
    let mut file = File::create_new(required(cli, "out")?)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub(super) fn execute(cli: &Cli) -> Result<Value, GoalError> {
    if cli.command == "price-inputs" {
        let input = anchor::capture(cli)?;
        let raw = serde_json::to_vec(&input)?;
        save(cli, &raw)?;
        return Ok(
            json!({"schema":input.schema,"sha256":sha256_hex(&raw),"windows":input.windows.len(),
            "physical_files":input.physical_files,"qualification_evidence":false}),
        );
    }
    let raw = read_bytes(required(cli, "plan")?)?;
    let source = read_bytes(required(cli, "inputs")?)?;
    if raw.len() > 65536 || source.len() > 65536 {
        return Err(fail("oversized price input"));
    }
    let input: Inputs = serde_json::from_slice(&source)?;
    let verify = cli.command == "verify-prices";
    let record = if verify {
        let file = read_bytes(required(cli, "report")?)?;
        if sha256_hex(&file) != required(cli, "sha256")? {
            return Err(fail("finite report digest changed"));
        }
        Some(file)
    } else {
        None
    };
    let physical_keys = ["file", "file-bin", "wave", "wave-bin"];
    let physical = physical_keys.iter().any(|key| cli.flags.contains_key(*key));
    if physical {
        for key in physical_keys {
            required(cli, key)?;
        }
        let mut flags = cli.flags.clone();
        flags.insert("file-sha256".into(), input.file_sha256.clone());
        let origin = Cli {
            command: "price-inputs".into(),
            flags,
            json: true,
        };
        if serde_json::to_vec(&anchor::capture(&origin)?)? != source {
            return Err(fail("finite source differs from physical evidence"));
        }
    }
    let docs = anchor::reconstruct(&input)?;
    let out = finite::study(&raw, &source, &docs)?;
    let bytes = serde_json::to_vec(&out)?;
    if let Some(stored) = record {
        if stored != bytes {
            return Err(fail("finite review does not reproduce"));
        }
    } else if cli.flags.contains_key("out") {
        save(cli, &bytes)?;
    } else if cli.json {
        return Ok(out);
    }
    Ok(
        json!({"schema":"qoredb-goals/finite-receipt/v1","sha256":sha256_hex(&bytes),
        "plan_sha256":out["plan_sha256"],"summary":out["summary"],"verified":verify,
        "physical_replay":physical,"qualification_evidence":false,"hardware_verified":false}),
    )
}
