//! Reconstruct the submissions and transfer calendar independently of mix-study.
use qoredb_goals::envelope::{Job, Plan};
use serde_json::{Value, json};

pub(super) fn validate(
    id: usize,
    case: &Value,
    p: &Plan,
    spec: &Value,
    fresh: bool,
) -> Result<Value, &'static str> {
    let small = if fresh {
        400 * (1 + id / 64)
    } else {
        200 + 800 * (id / 64)
    };
    let bulk = (1_000_000 - 500 * small) / 100_000;
    let arm = ["Journal", "Sliced", "State", "Split"][id % 4];
    let burst = id & 32 != 0;
    let shared = id & 16 != 0;
    let joint = id & 8 != 0;
    let private = id & 4 != 0;
    if *case
        != json!({"arm":arm,"small":small,"bulk":bulk,"burst":burst,
        "hot":shared,"joint":joint,"private":private})
        || p.schema != "qoredb-goals/envelope/v1"
        || spec["task"] != json!(p.task)
        || p.lanes.each_ref().map(Vec::len) != [small, bulk]
    {
        return Err("wrong profile or incomplete lanes");
    }
    if (
        p.frame_ns,
        p.hold_bytes,
        p.width,
        p.reserve_percent,
        p.probe_ns,
    ) != (10_000_000, 1_000_000, 8, 20, 32_000)
    {
        return Err("changed budget");
    }
    let mut packets = Vec::new();
    let mut guarded = 0;
    let mut serial = 0;
    let mut spill = 0;
    for (s, stream) in p.lanes.iter().enumerate() {
        for (i, j) in stream.iter().enumerate() {
            let time = match (s, burst) {
                (0, true) => i / (small / 10) * 900_000,
                (0, false) => 9_000_000 * i / small,
                (_, true) => 0,
                (_, false) => 6_000_000 * i / bulk,
            } as u64;
            let deadline = if s == 1 { 8_000_000 } else { 1_000_000 };
            if (j.at_ns, j.by_ns) != (time, (time + deadline).min(p.frame_ns) - 8000) {
                return Err("changed arrival or deadline");
            }
            let role = if s == 1 { 4 } else { i % 4 };
            let (payload, metadata) = match role {
                0 => (1000, 160),
                1 => (1000, if private { 288 } else { 160 }),
                2 => (1000, 128),
                3 => (0, 128),
                _ => (100_000, 160),
            };
            let barrier = joint && i == 4 && s == 0;
            let hot = role == 0 && shared;
            guarded += u64::from(hot);
            if j.hot != hot
                || j.after_other != u32::from(barrier)
                || j.held_bytes != metadata + payload
            {
                return Err("changed barrier or pressure");
            }
            let immediate = barrier || hot || arm == "State" || (s == 0 && arm == "Split");
            let extra = if barrier || hot { 8000 } else { 0 };
            let inline = if immediate { payload } else { 0 };
            if role != 2 {
                spill += inline;
            }
            if j.serial_ns != extra + metadata + inline {
                return Err("wrong serial price");
            }
            serial += j.serial_ns;
            if immediate || payload == 0 {
                if j.ready_ns != time {
                    return Err("changed inline readiness");
                }
            } else {
                let pieces = if arm == "Sliced" && s == 1 { 25 } else { 1 };
                for k in 1..=pieces {
                    packets.push((s, i, time, k, pieces, payload / pieces));
                }
            }
        }
    }
    let mut clock = 0;
    let mut stage = 0;
    let mut waits = [0; 2];
    while !packets.is_empty() {
        let first = packets.iter().map(|t| t.2).min().unwrap();
        clock = clock.max(first);
        let next = packets
            .iter()
            .enumerate()
            .filter(|(_, x)| x.2 <= clock)
            .min_by_key(|(_, x)| {
                if arm == "Sliced" {
                    (x.0 as u64, x.2, x.1, x.3)
                } else {
                    (x.2, 1 - x.0 as u64, x.1, x.3)
                }
            })
            .unwrap()
            .0;
        let (lane, i, time, part, parts, len) = packets.swap_remove(next);
        stage += len;
        clock += len * 5 / 2;
        if part == parts {
            let ready = clock + 200000;
            if p.lanes[lane][i].ready_ns != ready {
                return Err("changed staging time");
            }
            waits[lane] = waits[lane].max(ready - time);
        }
    }
    let waves = guarded.max((small + bulk).div_ceil(8) as u64);
    let metadata = small as u64 * (144 + if private { 32 } else { 0 }) + bulk as u64 * 160;
    let discarded = small as u64 * 250;
    let ceiling = (8_000_000u64.saturating_sub(serial)) / waves;
    Ok(json!({
        "useful":1_000_000,"discarded":discarded,"metadata":metadata,"stage":stage,"spill":spill,
        "serial_ns":serial,"stage_service_ns":stage*5/2,"stage_end_ns":if stage==0 {0}else{clock+200000},
        "max_prepare_ns":waits,"offered_bytes":1_000_000+discarded+metadata,"mean_ceiling_ns":ceiling
    }))
}

pub(super) fn jobs(plan: &Plan, begin: [usize; 2], end: [usize; 2]) -> impl Iterator<Item = &Job> {
    plan.lanes[0][begin[0]..end[0]]
        .iter()
        .chain(&plan.lanes[1][begin[1]..end[1]])
}
