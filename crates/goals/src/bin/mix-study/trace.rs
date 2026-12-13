use qoredb_goals::TaskKey;
use qoredb_goals::envelope::{Job, Plan};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub(super) struct Config {
    pub task: TaskKey,
    pub frame_ns: u64,
    small_span_ns: u64,
    bulk_span_ns: u64,
    small_reply_ns: u64,
    bulk_reply_ns: u64,
    pub first_read_ns: u64,
    stage_delay_ns: u64,
    stage_bytes_per_second: u64,
    critical_bytes_per_second: u64,
    reserve_percent: u32,
    positions: u32,
    pub hold_bytes: u64,
    pub probe_ns: u64,
    pub mixes: [[usize; 2]; 3],
    pub timers_ns: [u64; 6],
}

#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Arm {
    Journal,
    Sliced,
    State,
    Split,
}

#[derive(Serialize, Clone, Copy, Debug)]
pub(super) struct Case {
    pub small: usize,
    pub bulk: usize,
    pub burst: bool,
    pub hot: bool,
    pub joint: bool,
    pub private: bool,
    pub arm: Arm,
}

#[derive(Default, Serialize)]
pub(super) struct Work {
    useful: u64,
    discarded: u64,
    metadata: u64,
    stage: u64,
    spill: u64,
    serial_ns: u64,
    stage_service_ns: u64,
    stage_end_ns: u64,
    max_prepare_ns: [u64; 2],
    offered_bytes: u64,
    mean_ceiling_ns: u64,
}

#[derive(Clone, Copy)]
struct Transfer {
    lane: usize,
    id: usize,
    bytes: u64,
}

pub(super) fn make(c: Case, cfg: &Config) -> (Plan, Work) {
    let mut plan = Plan {
        schema: "qoredb-goals/envelope/v1".into(),
        task: cfg.task.clone(),
        width: cfg.positions,
        reserve_percent: cfg.reserve_percent,
        frame_ns: cfg.frame_ns,
        probe_ns: cfg.probe_ns,
        hold_bytes: cfg.hold_bytes,
        lanes: [vec![], vec![]],
    };
    let mut work = Work::default();
    let mut transfers = [vec![], vec![]];
    for lane in [0, 1] {
        let n = [c.small, c.bulk][lane];
        let span = [cfg.small_span_ns, cfg.bulk_span_ns][lane];
        let deadline = [cfg.small_reply_ns, cfg.bulk_reply_ns][lane];
        for id in 0..n {
            let at = if !c.burst {
                id as u64 * span / n as u64
            } else if lane == 1 {
                0
            } else {
                (id * 10 / n) as u64 * (span / 10)
            };
            let hot = lane == 0 && c.hot && id % 4 == 0;
            let joint = lane == 0 && c.joint && id == 4;
            let commit = lane == 1 || id % 4 < 2;
            let payload = if lane == 1 {
                100000
            } else if id % 4 == 3 {
                0
            } else {
                1000
            };
            let private = lane == 0 && c.private && id % 4 == 1;
            let meta = 128 + u64::from(commit) * 32 + u64::from(private) * 128;
            let stage = payload != 0
                && !hot
                && !joint
                && match c.arm {
                    Arm::Journal | Arm::Sliced => true,
                    Arm::State => false,
                    Arm::Split => lane == 1,
                };
            let late = if stage { 0 } else { payload };
            let serial = (meta + late) * 1_000_000_000u64;
            let serial_ns = serial.div_ceil(cfg.critical_bytes_per_second)
                + u64::from(hot || joint) * cfg.first_read_ns;
            plan.lanes[lane].push(Job {
                at_ns: at,
                ready_ns: at,
                by_ns: cfg.frame_ns.min(at + deadline) - cfg.first_read_ns,
                serial_ns,
                held_bytes: meta + payload,
                after_other: u32::from(joint),
                hot,
            });
            if stage {
                transfers[lane].push(Transfer {
                    lane,
                    id,
                    bytes: payload,
                });
                work.stage += payload;
            }
            work.offered_bytes += meta + payload;
            work.metadata += meta;
            work.serial_ns += serial_ns;
            if commit {
                work.useful += payload;
                work.spill += late;
            } else {
                work.discarded += payload;
            }
        }
    }
    let waves = (c.small + c.bulk)
        .div_ceil(cfg.positions as usize)
        .max(if c.hot { c.small / 4 } else { 0 });
    let budget = cfg.frame_ns * u64::from(100 - cfg.reserve_percent) / 100;
    work.mean_ceiling_ns = budget.saturating_sub(work.serial_ns) / waves as u64;
    assert_eq!(work.useful, 1_000_000);
    assert_eq!(
        work.offered_bytes,
        work.useful + work.discarded + work.metadata
    );
    simulate(cfg, &mut plan, transfers, c.arm == Arm::Sliced, &mut work);
    (plan, work)
}

fn simulate(cfg: &Config, p: &mut Plan, mut lanes: [Vec<Transfer>; 2], sliced: bool, w: &mut Work) {
    let mut at = [0, 0];
    let mut clock = 0;
    loop {
        let arrival = |lane: usize| {
            lanes[lane]
                .get(at[lane])
                .map_or(u64::MAX, |t| p.lanes[lane][t.id].at_ns)
        };
        let a = arrival(0);
        let b = arrival(1);
        if a.min(b) == u64::MAX {
            break;
        }
        clock = clock.max(a.min(b));
        let side = if a < b || (sliced && a <= clock) {
            0
        } else {
            1
        };
        let t = &mut lanes[side][at[side]];
        let count = if sliced && side == 1 {
            t.bytes.min(4000)
        } else {
            t.bytes
        };
        let rate = cfg.stage_bytes_per_second * u64::from(100 - cfg.reserve_percent);
        let ns = (count * 100_000_000_000).div_ceil(rate);
        w.stage_service_ns += ns;
        clock += ns;
        t.bytes -= count;
        if t.bytes == 0 {
            let job = &mut p.lanes[t.lane][t.id];
            job.ready_ns = clock + cfg.stage_delay_ns;
            w.max_prepare_ns[side] = w.max_prepare_ns[side].max(job.ready_ns - job.at_ns);
            w.stage_end_ns = job.ready_ns;
            at[side] += 1;
        }
    }
}
