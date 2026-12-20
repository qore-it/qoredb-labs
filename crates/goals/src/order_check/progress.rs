use super::*;
use qoredb_goals::convergence::{
    delivery, online,
    owner::{self, Funding},
};
use std::io::Write;

pub(super) fn funding(cli: &Cli) -> Result<Funding> {
    let [prices, routes] = inputs(
        cli,
        order::owner::PLAN,
        [("prices", "prices_sha256"), ("upstream", "upstream_sha256")],
    )?;
    owner::space(&prices, &routes)
}

pub(super) fn delivery_space(cli: &Cli) -> Result<Value> {
    let is_online = matches!(cli.command.as_str(), "online-space" | "verify-online");
    let [prices, routes, receipt] = inputs(
        cli,
        if is_online {
            online::PLAN
        } else {
            delivery::PLAN
        },
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
        ],
    )?;
    if is_online {
        online::space(&prices, &routes, &receipt)
    } else {
        delivery::space(&prices, &routes, &receipt)
    }
}

fn inputs<const N: usize>(
    cli: &Cli,
    plan_bytes: &[u8],
    names: [(&str, &str); N],
) -> Result<[Vec<u8>; N]> {
    let raw = pinned(
        Path::new(required(cli, "plan")?),
        &sha256_hex(plan_bytes),
        65536,
    )?;
    let plan: Value = serde_json::from_slice(&raw)?;
    let mut bytes = std::array::from_fn(|_| Vec::new());
    for ((name, field), out) in names.into_iter().zip(&mut bytes) {
        *out = pinned(
            Path::new(required(cli, name)?),
            plan[field]
                .as_str()
                .ok_or_else(|| bad("missing prior digest"))?,
            4 << 20,
        )?;
    }
    Ok(bytes)
}

pub(super) fn emit(cli: &Cli, report: &Value) -> Result<ExitCode> {
    let bytes = serde_json::to_vec(report)?;
    require(bytes.len() <= 4 << 20, "order output too large")?;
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
