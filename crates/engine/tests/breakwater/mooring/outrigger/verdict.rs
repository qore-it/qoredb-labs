//! Cross-arm gate and comparison assessment; misses stay recorded, not fatal.
use super::super::fairway::{DEADLINE_NS, MAX_CALLERS, SERVICE_BUDGET_NS};
use super::{BUSY, POLICIES, arm};
use serde_json::{Value, json};

const MAX_UNCONFIRMED: u64 = 128 << 20;
const MAX_END_DEBT: u64 = 8;
const MAX_PEAK_LAG: u64 = 192;
const MAX_AGE_NS: u64 = 2_000_000_000;
const FLOW_METRICS: [&str; 8] = [
    "peak_unconfirmed",
    "overlapped_steps",
    "wait_ns",
    "drain_ns",
    "steps",
    "step_ns",
    "max_step_ns",
    "final_ns",
];

fn value(row: &Value, key: &str) -> Option<u64> {
    row.get(key)?.as_u64()
}

fn flow(row: &Value, key: &str) -> Option<u64> {
    row.get("flow")?.get(key)?.as_u64()
}

fn flag(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool) == Some(true)
}

fn flow_valid(row: &Value) -> bool {
    FLOW_METRICS.iter().all(|key| flow(row, key).is_some())
}

fn audit_gate(row: &Value) -> bool {
    let Some(audit) = row.get("audit") else {
        return false;
    };
    flag(audit, "audit_met")
        && audit
            .get("end_debt")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= MAX_END_DEBT)
        && audit
            .get("peak_lag")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= MAX_PEAK_LAG)
        && audit
            .get("max_age_ns")
            .and_then(Value::as_u64)
            .is_some_and(|n| n <= MAX_AGE_NS)
}

fn evidence(row: &Value) -> bool {
    flag(row, "coverage")
        && flag(row, "low_entry")
        && flag(row, "foreground_met")
        && value(row, "completion_ns").is_some()
        && value(row, "sync_stalls").is_some()
        && value(row, "stalls128").is_some()
        && audit_gate(row)
        && flow_valid(row)
}

fn overlap_gate(row: &Value) -> bool {
    evidence(row)
        && flag(row, "combined_met")
        && flag(row, "headroom_met")
        && flag(row, "reserve_with_audit")
        && value(row, "max_callers").is_some_and(|n| n <= MAX_CALLERS)
        && value(row, "service_ns").is_some_and(|n| n <= SERVICE_BUDGET_NS)
        && value(row, "completion_ns").is_some_and(|n| n <= DEADLINE_NS)
        && flow(row, "peak_unconfirmed").is_some_and(|n| n <= MAX_UNCONFIRMED)
        && flow(row, "overlapped_steps").is_some_and(|n| n > 0)
}

fn diff(a: Option<u64>, b: Option<u64>) -> Value {
    match (a, b) {
        (Some(a), Some(b)) => {
            let delta = i128::from(a) - i128::from(b);
            let bounded =
                i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX });
            Value::from(bounded)
        }
        _ => Value::Null,
    }
}

fn not_higher(a: Option<u64>, b: Option<u64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a <= b)
}

pub(super) fn assess(rows: &[Value]) -> Value {
    if rows.len() != 16
        || rows
            .iter()
            .enumerate()
            .any(|(i, row)| row["policy"] != POLICIES[i] || row["busy"] != BUSY[i])
    {
        return json!({
            "complete":false,"admitted_pairs":0,"pair_wins":0,
            "all_coverage":false,"all_low_entry":false,"all_host":false,
            "all_foreground":false,"all_flow":false,
            "all_overlap_gates":false,"all_before_serial":false,
            "all_deadline":false,"ceiling_met":false,"later_writes":false,
            "final_comparisons_valid":false,"all_final_not_longer":false,
            "all_sync_stalls_not_higher":false,"all_stalls128_not_higher":false,
            "raw_before_serial":0,"transfer_prediction":false,"operating_win":false,"pairs":[]
        });
    }
    let all_coverage = rows.iter().all(|row| flag(row, "coverage"));
    let all_low_entry = rows.iter().all(|row| flag(row, "low_entry"));
    let all_host = all_coverage && all_low_entry;
    let all_foreground = rows.iter().all(|row| flag(row, "foreground_met"));
    let all_flow = rows.iter().all(flow_valid);
    let mut pairs = Vec::with_capacity(4);
    let mut admitted_pairs = 0usize;
    let mut pair_wins = 0usize;
    let mut raw_before = 0;
    let mut all_before = true;
    let mut all_deadline = true;
    let mut all_ceiling = true;
    let mut all_later = true;
    let mut all_gates = true;
    let mut all_final_valid = true;
    let mut all_final_not_longer = true;
    let mut all_sync_stalls_not_higher = true;
    let mut all_stalls128_not_higher = true;
    for block in 0..4 {
        let serial = arm(block, "Serial");
        let overlap = arm(block, "Overlap");
        let end = arm(block, "End");
        let o = &rows[overlap];
        let s = &rows[serial];
        let e = &rows[end];
        let o_ok = evidence(o);
        let s_ok = evidence(s);
        let e_ok = evidence(e);
        let admitted = o_ok && s_ok;
        let faster = matches!(
            (value(o, "completion_ns"), value(s, "completion_ns")),
            (Some(o), Some(s)) if o < s
        );
        raw_before += usize::from(faster);
        let before = admitted && faster;
        let deadline = value(o, "completion_ns").is_some_and(|n| n <= DEADLINE_NS);
        let ceiling = flow(o, "peak_unconfirmed").is_some_and(|n| n <= MAX_UNCONFIRMED);
        let later = flow(o, "overlapped_steps").is_some_and(|n| n > 0);
        let gate = overlap_gate(o);
        let final_valid = o_ok && e_ok;
        let final_overlap = flow(o, "final_ns");
        let final_end = flow(e, "final_ns");
        let sync_overlap = value(o, "sync_stalls");
        let sync_end = value(e, "sync_stalls");
        let stalls_overlap = value(o, "stalls128");
        let stalls_end = value(e, "stalls128");
        let final_not_longer = not_higher(final_overlap, final_end);
        let stalls_not_higher = not_higher(sync_overlap, sync_end);
        let stalls128_not_higher = not_higher(stalls_overlap, stalls_end);
        if admitted {
            admitted_pairs += 1;
        }
        if admitted && before && deadline && ceiling && later && gate {
            pair_wins += 1;
        }
        all_before &= admitted && before;
        all_deadline &= deadline;
        all_ceiling &= ceiling;
        all_later &= later;
        all_gates &= gate;
        all_final_valid &= final_valid;
        all_final_not_longer &= final_valid && final_not_longer;
        all_sync_stalls_not_higher &= final_valid && stalls_not_higher;
        all_stalls128_not_higher &= final_valid && stalls128_not_higher;
        pairs.push(json!({
            "block":block,"serial_arm":serial,"overlap_arm":overlap,"end_arm":end,
            "overlap_evidence":o_ok,"serial_evidence":s_ok,"end_evidence":e_ok,
            "admitted":admitted,"overlap_before_serial":before,"raw_faster":faster,
            "overlap_deadline":deadline,"overlap_gate":gate,
            "ceiling":ceiling,"later_writes":later,
            "final_comparison_valid":final_valid,
            "overlap_final_ns":final_overlap,"end_final_ns":final_end,
            "final_delta_ns":diff(final_overlap,final_end),
            "final_not_longer":final_valid && final_not_longer,
            "overlap_sync_stalls":sync_overlap,"end_sync_stalls":sync_end,
            "sync_stalls_delta":diff(sync_overlap,sync_end),
            "sync_stalls_not_higher":final_valid && stalls_not_higher,
            "overlap_stalls128":stalls_overlap,"end_stalls128":stalls_end,
            "stalls128_delta":diff(stalls_overlap,stalls_end),
            "stalls128_not_higher":final_valid && stalls128_not_higher
        }));
    }
    let operating_win = all_host
        && all_foreground
        && all_flow
        && all_gates
        && admitted_pairs == 4
        && pair_wins == 4
        && all_before
        && all_deadline
        && all_ceiling
        && all_later
        && all_final_valid;
    json!({
        "complete":true,"admitted_pairs":admitted_pairs,"pair_wins":pair_wins,
        "all_coverage":all_coverage,"all_low_entry":all_low_entry,"all_host":all_host,
        "all_foreground":all_foreground,"all_flow":all_flow,
        "all_overlap_gates":all_gates,"all_before_serial":all_before,
        "all_deadline":all_deadline,"ceiling_met":all_ceiling,"later_writes":all_later,
        "final_comparisons_valid":all_final_valid,
        "all_final_not_longer":all_final_not_longer,
        "all_sync_stalls_not_higher":all_sync_stalls_not_higher,
        "all_stalls128_not_higher":all_stalls128_not_higher,
        "raw_before_serial":raw_before,
        "transfer_prediction":all_host && all_flow && raw_before==4 && all_deadline && all_ceiling && all_later,
        "operating_win":operating_win,"pairs":pairs
    })
}
