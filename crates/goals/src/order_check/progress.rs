use super::*;
use qoredb_goals::convergence::{
    address, causal, delivery, layout, lifecycle, native, online,
    owner::{self, Funding},
};
use std::io::Write;

pub(super) fn prior_flags(command: &str) -> &'static [&'static str] {
    const INPUTS: &[&str] = &[
        "bin",
        "work",
        "sha256",
        "wave",
        "wave-bin",
        "file",
        "file-bin",
        "mount",
        "mount-bin",
        "scan",
        "scan-bin",
        "scan-sha256",
        "value",
        "value-bin",
        "sector",
        "sector-bin",
        "routes",
        "routes-bin",
        "directory",
        "directory-bin",
        "columns",
        "columns-bin",
        "fence",
        "fence-bin",
        "custody",
        "custody-bin",
        "overlap",
        "overlap-bin",
        "pair",
        "pair-bin",
        "retire",
        "retire-bin",
        "admit",
        "admit-bin",
    ];
    let end = match command {
        "verify-readback" => return INPUTS,
        _ => command.strip_prefix("verify-").unwrap_or("wave"),
    };
    &INPUTS[..INPUTS.iter().position(|&s| s == end).unwrap_or(3)]
}

pub(super) const OWNER_FLAGS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "bin",
    "work",
    "sha256",
    "dispatch",
    "dispatch-bin",
    "dispatch-sha256",
    "out",
];

pub(super) fn funding(cli: &Cli) -> Result<Funding> {
    let [prices, routes] = inputs(
        cli,
        order::owner::PLAN,
        [("prices", "prices_sha256"), ("upstream", "upstream_sha256")],
    )?;
    owner::space(&prices, &routes)
}

pub(super) fn delivery_space(cli: &Cli) -> Result<Value> {
    type Model = fn(&[u8], &[u8], &[u8]) -> Result<Value>;
    let (plan, model): (&[u8], Model) = match cli.command.as_str() {
        "online-space" | "verify-online" => (online::PLAN, online::space),
        "layout-space" | "verify-layout" => (layout::PLAN, layout::space),
        "delivery-space" | "verify-delivery" => (delivery::PLAN, delivery::space),
        _ => return Err(bad("unknown delivery comparison")),
    };
    let [prices, routes, receipt] = inputs(
        cli,
        plan,
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
        ],
    )?;
    model(&prices, &routes, &receipt)
}

pub(super) fn lifecycle_space(cli: &Cli) -> Result<Value> {
    let [prices, routes, owner, layout] = inputs(
        cli,
        lifecycle::PLAN,
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
            ("layout", "layout_receipt_sha256"),
        ],
    )?;
    lifecycle::space(&prices, &routes, &owner, &layout)
}

pub(super) fn native_space(cli: &Cli) -> Result<Value> {
    let [prices, routes, owner, layout, lifecycle] = inputs(
        cli,
        native::PLAN,
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
            ("layout", "layout_receipt_sha256"),
            ("lifecycle", "lifecycle_receipt_sha256"),
        ],
    )?;
    native::space(&prices, &routes, &owner, &layout, &lifecycle)
}

pub(super) fn causal_space(cli: &Cli) -> Result<Value> {
    let raw = inputs(
        cli,
        causal::PLAN,
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
            ("layout", "layout_receipt_sha256"),
            ("lifecycle", "lifecycle_receipt_sha256"),
            ("native", "native_receipt_sha256"),
        ],
    )?;
    causal::space(raw.each_ref().map(Vec::as_slice))
}

pub(super) fn address_space(cli: &Cli) -> Result<Value> {
    let raw = inputs(
        cli,
        address::PLAN,
        [
            ("prices", "prices_sha256"),
            ("upstream", "upstream_sha256"),
            ("owner", "owner_receipt_sha256"),
            ("layout", "layout_receipt_sha256"),
            ("lifecycle", "lifecycle_receipt_sha256"),
            ("native", "native_receipt_sha256"),
            ("causal", "causal_receipt_sha256"),
        ],
    )?;
    address::space(raw.each_ref().map(Vec::as_slice))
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
