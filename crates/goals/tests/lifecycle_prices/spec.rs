use serde_json::{Value, json};

pub const LEDGER: u64 = 49_152;
pub const PROJECTIONS: [u64; 2] = [196_608, 81_920];
pub const RECEIPT: u64 = 4096;
pub const OBSERVER: u64 = 1000;
pub const LOCAL: [u64; 4] = [1000, 2000, 4000, 16_000];
pub const VOTE: [u64; 3] = [16_000, 32_000, 646_641];
pub(crate) const DECISION_RATE: u64 = 12_563;
pub(crate) const ORDER_BPS: u64 = 573_287_379;
pub(crate) const DAY: u64 = 86_400;
pub(crate) const WEEK: u64 = 604_800;
pub(crate) const MONTH: u64 = 2_592_000;
pub(crate) const SEARCH_FRONTIER: u64 = 100 * 255 * 32_768;
pub(crate) const USEFUL: u64 = 9_440;
pub(crate) const SPACE_MULT: u64 = 16;
pub(crate) fn u(v: &Value, k: &str) -> Result<u64, String> {
    v.get(k)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing {k}"))
}
pub(crate) fn b(v: &Value, k: &str) -> Result<bool, String> {
    v.get(k)
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("missing {k}"))
}
pub(crate) fn s(v: &Value, k: &str) -> Result<String, String> {
    v.get(k)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| format!("missing {k}"))
}
pub(crate) fn arr<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>, String> {
    v.get(k)
        .and_then(Value::as_array)
        .ok_or_else(|| format!("missing {k}"))
}
pub(crate) fn opt_u64(v: &Value, k: &str) -> Result<Option<u64>, String> {
    match v.get(k) {
        Some(Value::Null) => Ok(None),
        Some(x) => x.as_u64().map(Some).ok_or_else(|| format!("bad {k}")),
        None => Err(format!("missing {k}")),
    }
}
pub(crate) fn checked(x: u128, what: &str) -> Result<u64, String> {
    u64::try_from(x).map_err(|_| format!("{what} overflow"))
}
pub(crate) fn dn(n: u128, d: u128) -> u128 {
    n.div_ceil(d)
}

pub struct Pins<'a> {
    pub prices_sha: &'a str,
    pub upstream_sha: &'a str,
    pub upstream_plan_sha: &'a str,
    pub owner_receipt_sha: &'a str,
    pub layout_receipt_sha: &'a str,
    pub layout_plan_sha: &'a str,
    pub layout_space_sha: &'a str,
}

pub struct Rates {
    pub projection: u64,
    pub per: u64,
    pub hot: u64,
    pub stock: u64,
    pub space: u64,
    pub audit: u64,
    pub repair: u64,
    pub order: u64,
    pub search: u64,
}

impl Rates {
    pub fn derive(projection: u64) -> Result<Self, String> {
        if !PROJECTIONS.contains(&projection) {
            return Err("unknown lifecycle projection".into());
        }
        let f = u128::from(projection);
        let per = dn(f + u128::from(LEDGER), 2) * u128::from(DECISION_RATE);
        let hot = 3 * per;
        let stock = hot * u128::from(DAY);
        let space = dn(stock * 200, 80);
        let audit = dn(stock, u128::from(MONTH));
        let repair = dn(per * u128::from(DAY), u128::from(WEEK));
        let order = u128::from(ORDER_BPS) + repair;
        let search = u128::from(if projection == PROJECTIONS[1] {
            SEARCH_FRONTIER
        } else {
            0
        });
        Ok(Self {
            projection,
            per: checked(per, "per")?,
            hot: checked(hot, "hot")?,
            stock: checked(stock, "stock")?,
            space: checked(space, "space")?,
            audit: checked(audit, "audit")?,
            repair: checked(repair, "repair")?,
            order: checked(order, "order")?,
            search: checked(search, "search")?,
        })
    }
    pub(crate) fn no_retirement(&self) -> Result<Value, String> {
        let bytes = dn(u128::from(self.projection) + u128::from(LEDGER), 2) * 3;
        let useful = u128::from(USEFUL);
        let limit = useful * u128::from(SPACE_MULT);
        Ok(json!({
            "bytes_per_decision": checked(bytes, "bytes_per_decision")?,
            "useful_bytes": USEFUL,
            "ratio_floor": checked(bytes / useful, "ratio_floor")?,
            "ratio_ceil": checked(dn(bytes, useful), "ratio_ceil")?,
            "ratio_ppm": checked(dn(bytes * 1_000_000, useful), "ratio_ppm")?,
            "limit_multiple": SPACE_MULT,
            "limit_bytes_per_decision": checked(limit, "limit")?,
            "within_16x_limit": bytes <= limit,
        }))
    }
}

pub struct Calibration {
    pub histories: u64,
    pub useful: u64,
    pub ledger: u64,
    pub projection: u64,
    pub max_vote_plus_all_seals: u64,
}

pub(crate) fn calibration(raw: &Value, pins: &Pins<'_>) -> Result<Calibration, String> {
    if s(raw, "schema")? != "qoredb-goals/verify-layout/v1"
        || !b(raw, "verified")?
        || s(raw, "plan_sha256")? != pins.layout_plan_sha
        || s(raw, "space_sha256")? != pins.layout_space_sha
    {
        return Err("unverified D069 calibration".into());
    }
    for k in [
        "qualification_evidence",
        "representative",
        "hardware_verified",
        "deployment_authorized",
    ] {
        if b(raw, k)? {
            return Err(format!("D069 calibration sets {k}"));
        }
    }
    let samples = arr(raw, "samples")?;
    let (mut ledger, mut projection, mut useful, mut peak, mut count) =
        (0u64, 0u64, 0u64, 0u64, 0u64);
    for row in samples.iter().filter(|r| r["case"]["arm"] == "base") {
        let windows = arr(row, "windows")?;
        if windows.len() != 3 {
            return Err("D069 row does not carry three windows".into());
        }
        let (mut votes, mut largest) = (0u64, 0u64);
        for w in windows {
            let bytes = u(w, "frame_bytes")?;
            votes = votes.checked_add(bytes).ok_or("vote sum")?;
            largest = largest.max(bytes);
            useful = useful
                .checked_add(u(w, "budget_ns")? / 8)
                .ok_or("useful sum")?;
        }
        let stored = u(row, "ledger_growth")?;
        if stored < votes {
            return Err("ledger growth below accepted votes".into());
        }
        peak = peak.max(largest + (stored - votes));
        ledger = ledger.checked_add(stored).ok_or("ledger sum")?;
        projection = projection
            .checked_add(u(row, "projection_growth")?)
            .ok_or("projection sum")?;
        count += 1;
    }
    if (count, useful, ledger, projection) != (24, 996_864, 2_615_112, 11_483_872) || peak > LEDGER
    {
        return Err("D069 growth control changed".into());
    }
    Ok(Calibration {
        histories: count,
        useful,
        ledger,
        projection,
        max_vote_plus_all_seals: peak,
    })
}
