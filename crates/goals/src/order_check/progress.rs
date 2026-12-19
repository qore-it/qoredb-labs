use super::*;
use qoredb_goals::convergence::owner::{self, Funding};
use std::io::Write;

pub(super) fn funding(cli: &Cli) -> Result<Funding> {
    let raw = pinned(
        Path::new(required(cli, "plan")?),
        &sha256_hex(order::owner::PLAN),
        65536,
    )?;
    let plan: Value = serde_json::from_slice(&raw)?;
    let load = |name: &str, field: &str| {
        pinned(
            Path::new(required(cli, name)?),
            plan[field]
                .as_str()
                .ok_or_else(|| bad("missing prior digest"))?,
            4 << 20,
        )
    };
    owner::space(
        &load("prices", "prices_sha256")?,
        &load("upstream", "upstream_sha256")?,
    )
}

pub(super) fn emit(cli: &Cli, report: &Value) -> Result<ExitCode> {
    let bytes = serde_json::to_vec(report)?;
    require(bytes.len() <= 4 << 20, "owner output too large")?;
    if let Some(path) = cli.flags.get("out") {
        let mut out = fs::File::create_new(path)?;
        out.write_all(&bytes)?;
        out.sync_all()?;
    } else if cli.json {
        print_json(report)?;
        return Ok(ExitCode::SUCCESS);
    }
    let summary = report.get("summary").cloned().unwrap_or_else(|| {
        json!({
        "order_bps":report["order_bps"],"reserved_bytes":report["additional_reserved_bytes"]})
    });
    let digest = json!({"schema":report["schema"],"sha256":sha256_hex(&bytes),"plan_sha256":report["plan_sha256"],
        "verified":report["verified"]==true,"qualification_evidence":false,"summary":summary});
    if cli.json {
        print_json(&digest)?
    } else {
        println!("{}", serde_json::to_string_pretty(&digest)?)
    }
    Ok(ExitCode::SUCCESS)
}
