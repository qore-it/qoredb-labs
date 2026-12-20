//! Price installation and evidence after the vote, not instead of the vote.
use super::{Result, check, invalid, layout, upstream};
use crate::canonical::{digest_of, sha256_hex};
use serde_json::{Value, json};

mod clock;

pub const PLAN: &[u8] = include_bytes!("../../../../docs/research/lifecycle-plan.json");
pub const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/lifecycle-protocol.md");
pub const LEDGER: u64 = 49_152;
pub const PROJECTIONS: [u64; 2] = [196_608, 81_920];
pub const RECEIPT: u64 = 4096;
pub const OBSERVER: u64 = 1_000;
pub const LOCAL: [u64; 4] = [1_000, 2_000, 4_000, 16_000];
pub const MEMORY: u64 = 16_777_216;

fn n(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64()
        .ok_or_else(|| invalid("missing lifecycle price"))
}

fn validate(prices: &[u8], routes: &[u8], owner: &[u8], raw: &[u8]) -> Result<Value> {
    let p: Value = serde_json::from_slice(PLAN)?;
    let note: Value =
        serde_json::from_slice(include_bytes!("../../../../docs/research/layout-069.json"))?;
    check(
        p["schema"] == "qoredb-goals/lifecycle-plan/v1"
            && p["task"] == note["task"]
            && p["protocol_sha256"] == sha256_hex(PROTOCOL)
            && p["prices_sha256"] == sha256_hex(prices)
            && p["upstream_sha256"] == sha256_hex(routes)
            && p["owner_receipt_sha256"] == sha256_hex(owner)
            && p["layout_receipt_sha256"] == sha256_hex(raw)
            && p["layout_receipt_sha256"] == note["evidence_sha256"]
            && p["width"] == 8
            && p["windows"] == 3
            && p["repetitions"] == 4
            && p["contexts"] == 4
            && p["ledger_bytes"] == LEDGER
            && p["projection_bytes"] == json!(PROJECTIONS)
            && p["receipt_bytes"] == RECEIPT
            && p["observer_ns"] == OBSERVER
            && p["additional_stages"] == 3
            && p["local_ns"] == json!(LOCAL)
            && p["order_bps"] == layout::BASE_PEAK
            && p["decision_rate"] == 12563
            && p["extra_memory"] == MEMORY
            && p["qualification_evidence"] == false,
        "changed lifecycle plan or evidence",
    )?;
    Ok(p)
}

fn calibration(raw: &[u8], p: &Value) -> Result<Value> {
    let r: Value = serde_json::from_slice(raw)?;
    check(
        r["schema"] == "qoredb-goals/verify-layout/v1"
            && r["verified"] == true
            && r["plan_sha256"] == sha256_hex(layout::PLAN)
            && r["space_sha256"] == p["layout_space_sha256"]
            && [
                "qualification_evidence",
                "representative",
                "hardware_verified",
                "deployment_authorized",
            ]
            .iter()
            .all(|k| r[*k] == false),
        "unverified D069 calibration",
    )?;
    let rows = r["samples"]
        .as_array()
        .ok_or_else(|| invalid("missing D069 histories"))?;
    let (mut ledger, mut projection, mut useful, mut peak, mut count) = (0, 0, 0, 0, 0);
    for row in rows.iter().filter(|r| r["case"]["arm"] == "base") {
        let windows = row["windows"]
            .as_array()
            .filter(|w| w.len() == 3)
            .ok_or_else(|| invalid("missing D069 windows"))?;
        let mut votes = 0;
        let mut largest = 0;
        for w in windows {
            let bytes = n(w, "frame_bytes")?;
            votes += bytes;
            largest = largest.max(bytes);
            useful += n(w, "budget_ns")? / 8;
        }
        let stored = n(row, "ledger_growth")?;
        check(stored >= votes, "ledger smaller than accepted votes")?;
        peak = peak.max(largest + (stored - votes));
        ledger += stored;
        projection += n(row, "projection_growth")?;
        count += 1;
    }
    check(
        (count, useful, ledger, projection) == (24, 996864, 2615112, 11483872) && peak <= LEDGER,
        "D069 growth control changed",
    )?;
    Ok(
        json!({"histories":count,"useful":useful,"ledger":ledger,"projection":projection,
        "max_vote_plus_all_seals":peak,"observed_window_projection":false}),
    )
}

pub fn space(prices: &[u8], routes: &[u8], owner: &[u8], raw: &[u8]) -> Result<Value> {
    let plan = validate(prices, routes, owner, raw)?;
    let calibration = calibration(raw, &plan)?;
    let prior = layout::space(prices, routes, owner)?;
    check(
        digest_of(&prior)? == plan["layout_space_sha256"],
        "D069 price space changed",
    )?;
    let cold = PROJECTIONS
        .map(|p| upstream::lifecycle::price(prices, p))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    let (cells, summary) = clock::price(&prior, &cold)?;
    let out = json!({"schema":"qoredb-goals/lifecycle-space/v1","plan_sha256":sha256_hex(PLAN),
        "layout_space_sha256":plan["layout_space_sha256"],"layout_receipt_sha256":plan["layout_receipt_sha256"],
        "calibration":calibration,"cold":cold,"cells":cells,"summary":summary,
        "qualification_evidence":false,"representative":false,"hardware_verified":false,"deployment_authorized":false,
        "limits":["Frame growth is neither physical device traffic nor permanent payload.",
          "The one-day hot turnover assumes independently verified cold coverage. No retirement is authorized.",
          "The three local durable stages follow the protected vote. A short service price is not observed protection."]});
    check(
        serde_json::to_vec(&out)?.len() <= 4 << 20,
        "lifecycle report exceeds bound",
    )?;
    Ok(out)
}
