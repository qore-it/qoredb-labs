//! Charge the dispatch experiment alongside D064, never in place of its endpoints.
use super::{Result, check, invalid, plan::Plan, simulation::Model};
use crate::order::dispatch;
use serde_json::{Value, json};

pub const FRAME: u64 = 65536;
pub const LANES: u64 = 4;
pub const RESERVED: u64 = LANES * dispatch::STACK as u64 + 6 * FRAME;

pub(super) fn joins(earlier: &Value) -> Result<Vec<Value>> {
    let (p, b, designs) = Plan::parse(
        include_bytes!("../../../../docs/research/convergence-plan.json"),
        include_bytes!("../../../../docs/research/convergence-sources.json"),
    )?;
    let d = designs
        .into_iter()
        .find(|d| d.id() == "indexed-array8-scan-none-0-unit-foreground")
        .ok_or_else(|| invalid("missing scan control"))?;
    let rows = earlier["prices"]
        .as_array()
        .ok_or_else(|| invalid("missing D064 prices"))?;
    let routes = earlier["routes"]
        .as_array()
        .ok_or_else(|| invalid("missing D064 routes"))?;
    let mut joins = vec![];
    for (name, k) in [
        ("direct", 0),
        ("direct", 7),
        ("one-cycle", 6),
        ("two-fixed", 7),
        ("one-cycle", 8),
    ] {
        let row = rows
            .iter()
            .find(|r| r["route"] == name && r["priority"] == "foreground")
            .ok_or_else(|| invalid("missing voter path"))?;
        let path = routes
            .iter()
            .find(|r| r["route"] == name)
            .ok_or_else(|| invalid("missing route"))?;
        let scratch = u128::from(
            path["cycle"]["scratch_bytes"]
                .as_u64()
                .ok_or_else(|| invalid("bad scratch"))?,
        );
        let points: Vec<[u64; 3]> = serde_json::from_value(row["bands"][k]["minima"].clone())?;
        let mut allocations = vec![];
        for [pct, owners, width] in points {
            let mut memory = 0;
            let mut cpu = 0;
            for (idx, mut s) in p.scenarios.iter().cloned().enumerate() {
                s.capacity_pct = pct;
                s.owners = owners * s.pb / 2;
                s.lanes = width;
                let m = Model::build(&p, &b, &s, d)?;
                memory = memory.max(m.memory_bytes + u128::from(s.owners * width) * scratch);
                let ops: [u64; 7] = serde_json::from_value(path["traffic"][idx]["cpu"].clone())?;
                cpu = cpu.max(ops.into_iter().max().unwrap_or(0));
            }
            allocations.push(
                json!({"point":[pct,owners,width],"cold_peak_memory_bytes":memory,
                "combined_memory_bytes":memory+u128::from(RESERVED),
                "memory_fits":memory+u128::from(RESERVED)<=b.resident_bytes,
                "max_endpoint_work_per_rate_block":cpu}),
            );
        }
        joins.push(
            json!({"route":name,"service":earlier["services"][k],"cold_allocations":allocations}),
        );
    }
    Ok(joins)
}

pub fn space(prices: &[u8], upstream: &[u8]) -> Result<Value> {
    let envelope = super::dispatch::envelope(prices, upstream)?;
    let plan: Value = serde_json::from_slice(dispatch::PLAN)?;
    check(
        plan["schema"] == "qoredb-goals/dispatch-plan/v1"
            && plan["qualification_evidence"] == false
            && plan["workers"] == 3
            && plan["worker_stack_bytes"] == dispatch::STACK
            && plan["frame_reservation_bytes"] == FRAME
            && plan["repetitions"] == dispatch::REPEATS
            && plan["admitted_rounds"] == 1,
        "wrong worker reservation",
    )?;
    let earlier: Value = serde_json::from_slice(upstream)?;
    let controls = joins(&earlier)?;
    Ok(
        json!({"schema":"qoredb-goals/dispatch-space/v1","plan":plan,
        "plan_sha256":crate::canonical::sha256_hex(dispatch::PLAN),
        "controls":controls,"clocks":envelope,"qualification_evidence":false,
        "additional_cpu_contexts":LANES,"additional_reserved_bytes":RESERVED,
        "hardware_verified":false,"deployment_authorized":false,
        "assumptions":[
            "One admitted cohort, one caller, three workers, six framed packet buffers; not a measurement of allocator or kernel memory.",
            "Four CPU contexts must be funded separately. Endpoint byte operations are not nanoseconds of CPU time.",
            "No joint deployment credit for a computed clock, a missing cold allocation, a prepared response or a grouped arrival."
        ]}),
    )
}
