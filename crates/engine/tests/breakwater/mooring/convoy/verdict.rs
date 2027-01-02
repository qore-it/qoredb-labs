//! Trace-derived Convoy diagnostics, replay schedules and pair verdicts.
use super::super::fairway;
use super::evidence::{ArmData, FLOW_METRICS};
use super::schedule::{median, p99, replay, strict_overlap};
use super::{model, number};
use serde_json::{Value, json};

const MAX_UNCONFIRMED: u64 = 128 << 20;
const MAX_END_DEBT: u64 = 8;
const MAX_PEAK_LAG: u64 = 192;
const MAX_AGE_NS: u64 = 2_000_000_000;
pub(super) const PAIRS: [(usize, usize); 4] = [(0, 1), (3, 2), (4, 5), (7, 6)];

#[derive(Clone)]
pub(in super::super) struct ClassStats {
    pub blocks: u64,
    pub median_resolve_ns: u64,
    pub overlap_blocks: u64,
    pub overlap_pairs: u64,
    pub service_ns: u64,
    pub cohort_service_ns: u64,
    pub scheduled_p99_ns: u64,
    pub accepted_writes: u64,
    pub rejected_conflicts: u64,
    pub accepted_bytes: u64,
    pub timely_writes: u64,
    pub timely_bytes: u64,
}

#[derive(Clone)]
pub(in super::super) struct ArmStats {
    pub index: usize,
    pub variant: &'static str,
    pub busy: bool,
    pub overlap_blocks: u64,
    pub overlap_pairs: u64,
    pub median_resolve_ns: u64,
    pub service_ns: u64,
    pub cohort_service_ns: u64,
    pub free_resolve_service_ns: u64,
    pub scheduled_p99_ns: u64,
    pub accepted_cohort_writes: u64,
    pub rejected_cohort_conflicts: u64,
    pub additional_writes: u64,
    pub read_only_decisions: u64,
    pub polls: u64,
    pub acks: u64,
    pub accepted_cohort_bytes: u64,
    pub additional_bytes: u64,
    pub changed_bytes: u64,
    pub timely_cohort_writes: u64,
    pub timely_cohort_bytes: u64,
    pub timely_additional_writes: u64,
    pub timely_additional_bytes: u64,
    pub timely_useful_writes: u64,
    pub timely_useful_bytes: u64,
    pub exact_peak_callers: u64,
    pub optimistic_peak_callers: u64,
    pub observed_max_callers: u64,
    pub exact_busy_excess_ns: u64,
    pub optimistic_busy_excess_ns: u64,
    pub evidence: bool,
    pub operating_gate: bool,
    pub classes: [ClassStats; 4],
}

fn flag(row: &Value, key: &str) -> bool {
    row.get(key).and_then(Value::as_bool) == Some(true)
}

fn value(row: &Value, key: &str) -> Option<u64> {
    row.get(key).and_then(Value::as_u64)
}

fn flow_value(row: &Value, key: &str) -> Option<u64> {
    row.get("flow")?.get(key)?.as_u64()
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

pub(in super::super) fn evidence(row: &Value) -> bool {
    flag(row, "coverage")
        && flag(row, "low_entry")
        && flag(row, "foreground_met")
        && value(row, "completion_ns").is_some()
        && value(row, "sync_stalls").is_some()
        && value(row, "stalls128").is_some()
        && audit_gate(row)
        && FLOW_METRICS
            .iter()
            .all(|key| flow_value(row, key).is_some())
}

pub(in super::super) fn operating_gate(row: &Value) -> bool {
    evidence(row)
        && flag(row, "combined_met")
        && flag(row, "headroom_met")
        && flag(row, "reserve_with_audit")
        && value(row, "max_callers").is_some_and(|n| n <= fairway::MAX_CALLERS)
        && value(row, "service_ns").is_some_and(|n| n <= fairway::SERVICE_BUDGET_NS)
        && value(row, "completion_ns").is_some_and(|n| n <= fairway::DEADLINE_NS)
        && flow_value(row, "peak_unconfirmed").is_some_and(|n| n <= MAX_UNCONFIRMED)
        && flow_value(row, "overlapped_steps").is_some_and(|n| n > 0)
}

pub(in super::super) fn analyze_arm(data: &ArmData) -> ArmStats {
    let mut durations: [Vec<u64>; 4] = std::array::from_fn(|_| Vec::new());
    let mut waits: [Vec<u64>; 4] = std::array::from_fn(|_| Vec::new());
    let mut blocks = [0u64; 4];
    let mut overlap_blocks = [0u64; 4];
    let mut overlap_pairs = [0u64; 4];
    let mut service = [0u64; 4];
    let mut cohort_service = [0u64; 4];
    let mut accepted_writes = [0u64; 4];
    let mut rejected_conflicts = [0u64; 4];
    let mut accepted_bytes = [0u64; 4];
    let mut timely_writes = [0u64; 4];
    let mut timely_bytes = [0u64; 4];
    let mut all_durations = Vec::with_capacity(model::BLOCKS as usize);
    let mut all_waits = Vec::with_capacity(model::OFFERS as usize);
    let mut additional_writes = 0u64;
    let mut additional_bytes = 0u64;
    let mut timely_additional_writes = 0u64;
    let mut timely_additional_bytes = 0u64;
    let mut resolve_ns = Vec::with_capacity(model::BLOCKS as usize);
    let groups = &data.timeline.groups;
    for block in 0..model::BLOCKS {
        let class = (block % 4) as usize;
        blocks[class] += 1;
        let &(_, mask, start, end, lanes) = &data.resolve[block as usize];
        let elapsed = end - start;
        resolve_ns.push(elapsed);
        durations[class].push(elapsed);
        all_durations.push(elapsed);
        let mut pairs = 0u64;
        for i in 0..4 {
            for j in i + 1..4 {
                if strict_overlap(lanes[i], lanes[j]) {
                    pairs += 1;
                }
            }
        }
        if pairs > 0 {
            overlap_blocks[class] += 1;
        }
        overlap_pairs[class] += pairs;
        let base = (block * 4) as usize;
        let cohort = groups[base][2] - groups[base][1];
        cohort_service[class] += cohort;
        for slot in 0..4 {
            let group = groups[base + slot];
            service[class] += group[2] - group[1];
            let width = model::WIDTHS[slot];
            for member in 0..width {
                let due = (group[0] - 1 + member) * model::PERIOD_NS;
                let wait = group[2].checked_sub(due).unwrap();
                if slot == 0 {
                    waits[class].push(wait);
                }
                all_waits.push(wait);
            }
        }
        let reply = groups[base][2];
        let timely = reply <= model::HORIZON_NS;
        let bits = mask.count_ones() as u64;
        accepted_writes[class] += bits;
        rejected_conflicts[class] += 4 - bits;
        for member in 0..4 {
            if model::accepted(block, member) {
                let bytes = model::member_bytes(block, member);
                accepted_bytes[class] += bytes;
                if timely {
                    timely_writes[class] += 1;
                    timely_bytes[class] += bytes;
                }
            }
        }
        let slot7 = 8 * block + 7;
        additional_writes += 1;
        let bytes = model::ordinary_bytes(slot7);
        additional_bytes += bytes;
        if groups[base + 2][2] <= model::HORIZON_NS {
            timely_additional_writes += 1;
            timely_additional_bytes += bytes;
        }
    }
    assert_eq!(additional_writes, 512);
    assert_eq!(additional_bytes, sum_ordinary_bytes());
    assert_eq!(
        accepted_bytes.iter().sum::<u64>() + additional_bytes,
        model::expected_changed_bytes()
    );
    let classes: [ClassStats; 4] = std::array::from_fn(|class| {
        let mut d = std::mem::take(&mut durations[class]);
        let mut w = std::mem::take(&mut waits[class]);
        ClassStats {
            blocks: blocks[class],
            median_resolve_ns: median(&mut d),
            overlap_blocks: overlap_blocks[class],
            overlap_pairs: overlap_pairs[class],
            service_ns: service[class],
            cohort_service_ns: cohort_service[class],
            scheduled_p99_ns: p99(&mut w),
            accepted_writes: accepted_writes[class],
            rejected_conflicts: rejected_conflicts[class],
            accepted_bytes: accepted_bytes[class],
            timely_writes: timely_writes[class],
            timely_bytes: timely_bytes[class],
        }
    });
    let total_service: u64 = service.iter().sum();
    let total_cohort_service: u64 = cohort_service.iter().sum();
    assert_eq!(value(&data.row, "service_ns"), Some(total_service));
    let elapsed_sum: u64 = resolve_ns.iter().sum();
    let exact = replay(groups, &resolve_ns, false);
    let optimistic = replay(groups, &resolve_ns, true);
    ArmStats {
        index: data.index,
        variant: data.variant,
        busy: data.busy,
        overlap_blocks: overlap_blocks.iter().sum(),
        overlap_pairs: overlap_pairs.iter().sum(),
        median_resolve_ns: median(&mut all_durations),
        service_ns: total_service,
        cohort_service_ns: total_cohort_service,
        free_resolve_service_ns: total_service.saturating_sub(elapsed_sum),
        scheduled_p99_ns: p99(&mut all_waits),
        accepted_cohort_writes: accepted_writes.iter().sum(),
        rejected_cohort_conflicts: rejected_conflicts.iter().sum(),
        additional_writes,
        read_only_decisions: 511,
        polls: 513,
        acks: 512,
        accepted_cohort_bytes: accepted_bytes.iter().sum(),
        additional_bytes,
        changed_bytes: accepted_bytes.iter().sum::<u64>() + additional_bytes,
        timely_cohort_writes: timely_writes.iter().sum(),
        timely_cohort_bytes: timely_bytes.iter().sum(),
        timely_additional_writes,
        timely_additional_bytes,
        timely_useful_writes: timely_writes.iter().sum::<u64>() + timely_additional_writes,
        timely_useful_bytes: timely_bytes.iter().sum::<u64>() + timely_additional_bytes,
        exact_peak_callers: exact.peak_callers,
        optimistic_peak_callers: optimistic.peak_callers,
        observed_max_callers: number(&data.row, "max_callers"),
        exact_busy_excess_ns: exact.busy_excess_ns,
        optimistic_busy_excess_ns: optimistic.busy_excess_ns,
        evidence: evidence(&data.row),
        operating_gate: operating_gate(&data.row),
        classes,
    }
}

fn sum_ordinary_bytes() -> u64 {
    (0..model::BLOCKS)
        .map(|block| model::ordinary_bytes(8 * block + 7))
        .sum()
}

fn diff(a: u64, b: u64) -> i64 {
    let delta = i128::from(a) - i128::from(b);
    i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX })
}

fn reduction_bps(one: u64, four: u64) -> i64 {
    if one == 0 {
        return 0;
    }
    let delta = (i128::from(one) - i128::from(four)) * 10_000 / i128::from(one);
    i64::try_from(delta).unwrap_or(if delta < 0 { i64::MIN } else { i64::MAX })
}

pub(super) fn pair_verdict(
    block: usize,
    one: &ArmStats,
    four: &ArmStats,
    all_four_operating_gates: bool,
) -> Value {
    let admitted = one.evidence && four.evidence;
    let one_median = one.classes[0].median_resolve_ns;
    let four_median = four.classes[0].median_resolve_ns;
    let median_shorter = four_median < one_median;
    let overlap_observed = four.classes[0].overlap_blocks > 0 && four.overlap_blocks > 0;
    let one_service = one.classes[0].cohort_service_ns;
    let four_service = four.classes[0].cohort_service_ns;
    let service_10pct_less =
        one_service > 0 && u128::from(four_service) * 10 <= u128::from(one_service) * 9;
    let p99_not_worse = four.scheduled_p99_ns <= one.scheduled_p99_ns
        && four.classes[0].scheduled_p99_ns <= one.classes[0].scheduled_p99_ns;
    let no_lost_useful = four.timely_useful_writes >= one.timely_useful_writes
        && four.timely_useful_bytes >= one.timely_useful_bytes
        && four.accepted_cohort_writes >= one.accepted_cohort_writes;
    let worker = admitted && median_shorter && overlap_observed;
    let end_to_end =
        worker && service_10pct_less && p99_not_worse && no_lost_useful && all_four_operating_gates;
    let mut record = json!({
        "block":block,"one_arm":one.index,"four_arm":four.index,"busy":one.busy,
        "admitted":admitted,
        "one_median_resolve_ns":one_median,"four_median_resolve_ns":four_median,
        "resolve_delta_ns":diff(four_median,one_median),"median_shorter":median_shorter,
        "overlap_observed":overlap_observed,
        "one_independent_service_ns":one_service,"four_independent_service_ns":four_service,
        "service_delta_ns":diff(four_service,one_service),
        "service_reduction_bps":reduction_bps(one_service,four_service),
        "service_10pct_less":service_10pct_less,
        "one_scheduled_p99_ns":one.scheduled_p99_ns,
        "four_scheduled_p99_ns":four.scheduled_p99_ns,
        "p99_delta_ns":diff(four.scheduled_p99_ns,one.scheduled_p99_ns),
        "scheduled_p99_not_worse":p99_not_worse,
        "no_lost_useful":no_lost_useful,
        "worker_condition":worker,"end_to_end_advantage":end_to_end
    });
    record["one_independent_p99_ns"] = json!(one.classes[0].scheduled_p99_ns);
    record["four_independent_p99_ns"] = json!(four.classes[0].scheduled_p99_ns);
    record
}

pub(in super::super) fn arm_json(stats: &ArmStats, row: &Value) -> Value {
    let classes: Vec<Value> = stats
        .classes
        .iter()
        .enumerate()
        .map(|(index, class)| {
            json!({
                "class":model::CLASSES[index],"blocks":class.blocks,
                "median_resolve_ns":class.median_resolve_ns,
                "overlap_blocks":class.overlap_blocks,"overlap_pairs":class.overlap_pairs,
                "service_ns":class.service_ns,"cohort_service_ns":class.cohort_service_ns,
                "scheduled_p99_ns":class.scheduled_p99_ns,
                "accepted_writes":class.accepted_writes,
                "rejected_conflicts":class.rejected_conflicts,
                "accepted_bytes":class.accepted_bytes,
                "timely_writes":class.timely_writes,"timely_bytes":class.timely_bytes
            })
        })
        .collect();
    let audit = &row["audit"];
    let flow = &row["flow"];
    let clock = &row["clock"];
    let worker = json!({
            "overlap_blocks":stats.overlap_blocks,"overlap_pairs":stats.overlap_pairs,
            "median_resolve_ns":stats.median_resolve_ns,
            "median_resolve_independent_ns":stats.classes[0].median_resolve_ns,
            "service_ns":stats.service_ns,"cohort_service_ns":stats.cohort_service_ns,
            "free_resolve_service_ns":stats.free_resolve_service_ns,
            "scheduled_p99_ns":stats.scheduled_p99_ns,
            "exact_peak_callers":stats.exact_peak_callers,
            "optimistic_peak_callers":stats.optimistic_peak_callers,
            "observed_max_callers":stats.observed_max_callers,
            "exact_busy_excess_ns":stats.exact_busy_excess_ns,
            "optimistic_busy_excess_ns":stats.optimistic_busy_excess_ns,
            "classes":classes
    });
    let writes = json!({
            "accepted_cohort_writes":stats.accepted_cohort_writes,
            "rejected_cohort_conflicts":stats.rejected_cohort_conflicts,
            "additional_writes":stats.additional_writes,
            "read_only_decisions":stats.read_only_decisions,
            "polls":stats.polls,"acks":stats.acks,
            "accepted_cohort_bytes":stats.accepted_cohort_bytes,
            "additional_bytes":stats.additional_bytes,
            "changed_bytes":stats.changed_bytes,
            "timely_useful_cohort_writes":stats.timely_cohort_writes,
            "timely_useful_cohort_bytes":stats.timely_cohort_bytes,
            "timely_additional_writes":stats.timely_additional_writes,
            "timely_additional_bytes":stats.timely_additional_bytes,
            "timely_useful_writes":stats.timely_useful_writes,
            "timely_useful_bytes":stats.timely_useful_bytes
    });
    let gates = json!({
            "coverage":row["coverage"],"low_entry":row["low_entry"],
            "foreground_met":row["foreground_met"],"combined_met":row["combined_met"],
            "headroom_met":row["headroom_met"],"reserve_with_audit":row["reserve_with_audit"],
            "evidence":stats.evidence,"operating_gate":stats.operating_gate,
            "max_callers":row["max_callers"],"service_ns":row["service_ns"],
            "completion_ns":row["completion_ns"],"switch_n":row["switch_n"],
            "switch_ns":row["switch_ns"],"in_window_bytes":row["in_window_bytes"],
            "first_checkpoint_bytes":row["checkpoints"][0][3],
            "audit_met":audit["audit_met"],"end_debt":audit["end_debt"],
            "peak_lag":audit["peak_lag"],"max_age_ns":audit["max_age_ns"],
            "audit_drain_ns":audit["drain_ns"],"occupancy_ns":audit["occupancy_ns"],
            "notify_ns":row["notify_ns"],"peak_unconfirmed":flow["peak_unconfirmed"],
            "overlapped_steps":flow["overlapped_steps"],"flow_final_ns":flow["final_ns"],
            "flow_wait_ns":flow["wait_ns"],"flow_drain_ns":flow["drain_ns"]
    });
    json!({
        "index":stats.index,"variant":stats.variant,"busy":stats.busy,
        "worker":worker,"writes":writes,"gates":gates,"clock":clock
    })
}

pub(super) fn assessment(plan: &str, data: &[ArmData], stats: &[ArmStats]) -> Value {
    let all_four_operating_gates = stats
        .iter()
        .filter(|arm| arm.variant == "Four")
        .all(|arm| arm.operating_gate);
    let pairs: Vec<Value> = PAIRS
        .iter()
        .enumerate()
        .map(|(block, &(one, four))| {
            pair_verdict(block, &stats[one], &stats[four], all_four_operating_gates)
        })
        .collect();
    let arms: Vec<Value> = stats
        .iter()
        .zip(data)
        .map(|(stats, data)| arm_json(stats, &data.row))
        .collect();
    let admitted_pairs = pairs.iter().filter(|p| p["admitted"] == true).count();
    let worker_pairs = pairs
        .iter()
        .filter(|p| p["worker_condition"] == true)
        .count();
    let service_pairs = pairs
        .iter()
        .filter(|p| p["service_10pct_less"] == true)
        .count();
    let p99_pairs = pairs
        .iter()
        .filter(|p| p["scheduled_p99_not_worse"] == true)
        .count();
    let useful_pairs = pairs.iter().filter(|p| p["no_lost_useful"] == true).count();
    let end_to_end_pairs = pairs
        .iter()
        .filter(|p| p["end_to_end_advantage"] == true)
        .count();
    json!({
        "schema":"qoredb-labs/convoy-assessment/v1","protocol_sha256":plan,
        "arms":arms,"pairs":pairs,
        "all_four_operating_gates":all_four_operating_gates,
        "admitted_pairs":admitted_pairs,"worker_pairs":worker_pairs,
        "service_pairs":service_pairs,"scheduled_p99_pairs":p99_pairs,
        "useful_pairs":useful_pairs,"end_to_end_pairs":end_to_end_pairs,
        "all_worker_conditions":admitted_pairs == 4 && worker_pairs == 4,
        "all_end_to_end":admitted_pairs == 4 && end_to_end_pairs == 4,
        "optimistic_budget_all_four":stats
            .iter().filter(|arm| arm.variant == "Four")
            .all(|arm| arm.optimistic_peak_callers <= fairway::MAX_CALLERS
                && arm.optimistic_busy_excess_ns == 0)
    })
}
