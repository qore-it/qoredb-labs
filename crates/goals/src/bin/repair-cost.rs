//! Sustained byte rates on the frozen Mix calendars. No measured device speeds.
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{env, error::Error, fs};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/repair-plan.json");
const DAY: u64 = 86400;
const AUDIT: u64 = 30 * DAY;
const T: u64 = 7 * DAY;
const MILLION: u64 = 1_000_000;

#[derive(Deserialize)]
struct Prior {
    id: u64,
    pb: u64,
    history_bytes: u64,
    growth: u64,
    reads_bps: u64,
    writes_bps: u64,
    audit_bps: u64,
    repair_bps: u64,
    probe: bool,
}

#[derive(Clone, Copy, Serialize)]
enum Code {
    Four,
    Three,
    Pair,
    Access,
    Edge,
}
use Code::*;

impl Code {
    fn stored(self, n: u64) -> u64 {
        match self {
            Four => n,
            Three => (3 * n).div_ceil(4),
            Pair | Access => n.div_ceil(2),
            Edge => (3 * n).div_ceil(5),
        }
    }

    // Return total cold bytes per helper over the entire rebuild window.
    fn route(self, remote: u64, slow_bps: u64) -> [u64; 3] {
        let ideal = match self {
            Four | Pair => remote / 3,
            Three | Access => remote / 4,
            Edge => remote / 5,
        };
        let slow = ideal.min(slow_bps * T);
        let fast = match self {
            Four | Pair => (remote - slow).div_ceil(2),
            Three => (self.stored(remote) - slow).div_ceil(2),
            Access => remote.div_ceil(2) - slow,
            Edge => (remote - 3 * slow).div_ceil(2),
        };
        [fast, fast, slow]
    }
}

#[derive(Serialize)]
struct Rates {
    id: u64,
    pb: u64,
    code: Code,
    slow_pct: u64,
    reuse_pct: u64,
    timing: bool,
    stored: u64,
    spare: u64,
    steady_read: u64,
    steady_write: u64,
    audit_owner: u64,
    link: [u64; 3],
    helper_read: [u64; 3],
    audit_overlap: [u64; 3],
    spare_read: u64,
    spare_write: u64,
    ingress: u64,
    target_write: u64,
    restore: u64,
    cold_floor: u64,
    read: u64,
    write: u64,
    endpoints: bool,
    directional: bool,
    shared: bool,
    credited_endpoints: bool,
    credited_directional: bool,
    credited_shared: bool,
}

fn rates(p: &Prior, code: Code, slow_pct: u64, reuse_pct: u64) -> Rates {
    let pb = p.pb;
    let hot = p.growth * DAY;
    let cold = p.history_bytes - hot;
    let spare = cold * reuse_pct / 100;
    let remote = cold - spare;
    let node = hot + code.stored(cold);
    let stored = 4 * node + spare;
    let audit_owner = node.div_ceil(AUDIT);
    let archive = code.stored(p.growth);
    let spare_write = p.growth * reuse_pct / 100;
    let spare_audit = spare.div_ceil(AUDIT);
    let hot_reads = p.reads_bps - p.audit_bps - p.repair_bps;
    let live = hot_reads + p.growth + spare_write;
    let steady_read = live + 4 * audit_owner + spare_audit;
    let steady_write = p.writes_bps - p.repair_bps + 4 * archive + spare_write;
    let lane = pb * 800 * MILLION;
    let slow_cap = lane * slow_pct / 100;
    let source_cap = pb * 1280 * MILLION;
    let flow = code.route(remote, slow_cap);
    let link = std::array::from_fn(|i| (flow[i] + if i == 2 { 0 } else { hot / 2 }).div_ceil(T));
    let helper_read =
        std::array::from_fn(|i| link[i] + audit_owner + if i == 2 { 0 } else { live.div_ceil(2) });
    let audit_overlap = flow.map(|bytes| (bytes / AUDIT).min(audit_owner));
    let local = spare.div_ceil(T);
    let spare_read = spare_audit + local;
    let ingress = link.iter().sum::<u64>() + local;
    let restore = node.div_ceil(T);
    let target_write = p.growth + archive + restore;
    let read = steady_read + ingress;
    let write = steady_write + restore;
    let credited = read - audit_overlap.iter().sum::<u64>();
    let pool = pb * 4000 * MILLION;
    let common = link[0] <= lane
        && link[1] <= lane
        && link[2] <= slow_cap
        && ingress <= pb * 1800 * MILLION
        && target_write <= pb * 1920 * MILLION
        && spare_read <= source_cap
        && restore >= 500 * MILLION;
    let endpoints = common && helper_read.iter().all(|&n| n <= source_cap);
    let credited_endpoints =
        common && (0..3).all(|i| helper_read[i] - audit_overlap[i] <= source_cap);
    // Cut with the slow link available for its entire window.
    let output = code.stored(remote);
    let residual = remote - output;
    let cold_floor = output
        .max((3 * residual).div_ceil(2))
        .max((2 * residual).saturating_sub(slow_cap * T))
        .div_ceil(T);
    Rates {
        id: p.id,
        pb,
        code,
        slow_pct,
        reuse_pct,
        timing: p.probe,
        stored,
        spare,
        steady_read,
        steady_write,
        audit_owner,
        link,
        helper_read,
        audit_overlap,
        spare_read,
        spare_write,
        ingress,
        target_write,
        restore,
        cold_floor,
        read,
        write,
        endpoints,
        directional: read.max(write) <= pool,
        shared: read + write <= pool,
        credited_endpoints,
        credited_directional: credited.max(write) <= pool,
        credited_shared: credited + write <= pool,
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [path] = args.as_slice() else {
        return Err("usage: repair-cost MIX_PACKET".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    let bytes = fs::read(path)?;
    let input = sha256_hex(&bytes);
    if input != spec["mix_sha256"] {
        return Err("Mix input digest mismatch".into());
    }
    let mut packet: Value = serde_json::from_slice(&bytes)?;
    let prior: Vec<Prior> = serde_json::from_value(packet["costs"].take())?;
    let mut rows = Vec::new();
    for p in &prior {
        for code in [Four, Three, Pair, Access, Edge] {
            for slow in [100, 25, 0] {
                for reuse in [0, 50] {
                    rows.push(rates(p, code, slow, reuse));
                }
            }
        }
    }
    let output = json!({"schema":"qoredb-repair/rates/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"mix_sha256":input,"rows":rows});
    println!("{output}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saturated_slow_link_displaces_native_repair() {
        let r = T * 60;
        assert_eq!(Edge.route(r, 12), [12 * T; 3]);
        assert_eq!(Access.route(r, 15), [15 * T; 3]);
        assert_eq!(Three.route(r, 5), [20 * T, 20 * T, 5 * T]);
        assert_eq!(Access.route(r, 5), [25 * T, 25 * T, 5 * T]);
        assert_eq!(Edge.route(r, 5), [45 * T / 2, 45 * T / 2, 5 * T]);
        for code in [Pair, Access, Edge] {
            assert_eq!(code.route(r, 0), [30 * T, 30 * T, 0]);
        }
    }
}
