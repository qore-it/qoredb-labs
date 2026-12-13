use super::{ARMS, FLIGHTS, Graph, Result, SIZES};
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    gate_space::{Bypass, Plan, Report, Witness},
};
use std::{fs, path::Path};

fn prove(p: &Plan, w: &Witness, omit: Option<usize>) -> Result<()> {
    let mut at = vec![None; p.nodes.len()];
    let last = p.nodes.len() - 1;
    let mut prior = None;
    for &(id, choice) in &w.support {
        if prior.is_some_and(|i| i >= id) || id > last || Some(id) == omit {
            return Err("invalid support".into());
        }
        prior = Some(id);
        let node = &p.nodes[id];
        let mut now = 0;
        if let Some(i) = choice {
            let needs = node.paths.get(i).ok_or("unknown route")?;
            if needs.is_empty() {
                return Err("unjustified action".into());
            }
            for &q in needs {
                now = now.max(at.get(q).copied().flatten().ok_or("unproved input")?);
            }
        } else if !node.paths.is_empty() {
            return Err("not an external fact".into());
        }
        at[id] = Some(now + node.ns + u64::from(node.flights) * w.propagation_ns);
    }
    if at[last] != Some(w.end_ns) || w.critical.last() != Some(&last) {
        return Err("wrong finish".into());
    }
    let mut cost = 0;
    let mut previous = None;
    for &id in &w.critical {
        let node = p.nodes.get(id).ok_or("unknown critical action")?;
        if !w.support.iter().any(|&(index, k)| {
            index == id
                && match (previous, k) {
                    (None, None) => true,
                    (Some(j), Some(branch)) => node.paths[branch].contains(&j),
                    _ => false,
                }
        }) {
            return Err("unlinked critical chain".into());
        }
        cost += node.ns + u64::from(node.flights) * w.propagation_ns;
        if at[id] != Some(cost) {
            return Err("non-critical chain".into());
        }
        previous = Some(id);
    }
    Ok(())
}

pub(super) fn check(dir: &Path, i: usize, g: &Graph) -> Result<usize> {
    let k = SIZES[i / 36];
    let parts = [1, 5, 25][(i / 12) % 3];
    let skew = 1000 * ((i / 6) % 2) as u64;
    let arm = ARMS[i % 6];
    if g.id != i || g.k != k || g.pieces != parts || g.skew != skew || g.arm != arm {
        return Err("changed graph grid".into());
    }
    let blob = fs::read(dir.join(format!("{i}.json")))?;
    let (mut p, r, bypass): (Plan, Report, Bypass) = serde_json::from_slice(&blob)?;
    if sha256_hex(&blob) != g.proof_sha256
        || digest_of(&p)? != g.plan_sha256
        || r.plan_sha256 != g.plan_sha256
        || r.bypass.is_some()
        || r.qualification_evidence
        || r.unbounded
        || r.limit_ns != 13896
        || p.limit_ns != 13896
        || p.probe_ns != 250
        || p.nodes.len() != g.nodes
        || p.required.len() != g.facts
        || !p.disabled.is_empty()
        || p.nodes.len() < 2
        || p.nodes.len() > 8192
        || p.nodes.last().unwrap().name != "eligible"
    {
        return Err("invalid receipt or verdict".into());
    }
    // Every real graph is a conjunction. Walk it from the sink to check omissions.
    let mut reached = vec![false; p.nodes.len()];
    *reached.last_mut().unwrap() = true;
    let mut mandatory = vec![];
    for (id, n) in p.nodes.iter().enumerate().rev() {
        if !reached[id] || n.paths.len() > 1 || n.ns > 100000 || n.flights > 1 {
            return Err("disconnected or alternative step".into());
        }
        for &j in n.paths.iter().flatten() {
            if j >= id {
                return Err("noncausal graph".into());
            }
            reached[j] = true;
        }
        if n.name.ends_with(".sealed")
            || n.name.ends_with(".pinned")
            || n.name.ends_with(".permit")
            || n.name.ends_with(".compare")
            || ["serial-issuer", "prebound"].contains(&n.name.as_str())
        {
            mandatory.push(id);
        }
    }
    let streams = match arm {
        "Resident" => 0,
        "Known" | "Serial" => 2,
        _ => 3,
    };
    let mut expected = streams * k + 5;
    for role in ["A", "B", "I"] {
        let depths = p
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.name.starts_with(&format!("{role}.fold.")))
            .map(|(id, _)| id)
            .collect::<Vec<_>>();
        if let Some(last) = depths.last() {
            if depths.len() != k - 1 {
                return Err("wrong reduction tree size".into());
            }
            mandatory.push(*last);
        }
    }
    mandatory.sort_unstable();
    if arm == "Resident" {
        expected = 5;
    }
    if mandatory != p.required || g.facts != expected {
        return Err("missing content, issuer or binding gate".into());
    }
    let chunk = 100000 / (k as u64 * parts);
    let update = chunk.div_ceil(2) + 32;
    let last = parts * chunk + skew + update + (parts - 1) * update.saturating_sub(chunk);
    let tree = last + 128 * (1 + u64::from(k.ilog2()));
    let fixed = 160
        + match arm {
            "Resident" => 192,
            "Serial" => 50000.max(tree),
            _ => tree,
        };
    let slope = if arm == "Joined" { 3 } else { 1 };
    let limit = 13896u64.checked_sub(fixed).map(|v| v / slope);
    let work = (k as u64) * (parts * update + 128) + (k as u64 - 1) * 128;
    let charge = match arm {
        "Resident" => [0; 3],
        "Serial" => [50000, work, work],
        "Known" => [0, work, work],
        _ => [work; 3],
    };
    if g.limit != limit
        || g.times != FLIGHTS.map(|x| fixed + x * slope)
        || g.active_ns != charge
        || r.best.as_ref().map(|v| v.propagation_ns) != limit
    {
        return Err(format!("price mismatch graph {i}").into());
    }
    for (test, x) in [
        (r.probe.as_ref(), Some(250)),
        (r.best.as_ref(), limit),
        (r.miss.as_ref(), Some(limit.map_or(0, |v| v + 1))),
    ] {
        if test.map(|v| v.propagation_ns) != x {
            return Err("missing price witness".into());
        }
        if let Some(w) = test {
            if w.end_ns != fixed + slope * w.propagation_ns || w.support.len() != g.nodes {
                return Err("changed service".into());
            }
            prove(&p, w, None)?;
        }
    }
    let last = p.nodes.last_mut().unwrap();
    if last.paths.first().is_none_or(|v| v.len() != 2)
        || !p.required.contains(&g.omitted)
        || bypass.omitted != g.omitted
        || bypass.path.propagation_ns != 0
    {
        return Err("bad bypass challenge".into());
    }
    last.paths.push(vec![last.paths[0][0]]);
    prove(&p, &bypass.path, Some(g.omitted))?;
    Ok(g.nodes)
}
