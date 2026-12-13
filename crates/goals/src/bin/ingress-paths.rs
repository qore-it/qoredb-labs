//! Compile the frozen ingress variants into release graphs.
use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    gate_space::{self, Action, Plan},
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/ingress-plan.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;
const ARMS: [&str; 6] = ["Serial", "Joined", "Log", "Local", "Known", "Resident"];
const FLIGHTS: [u64; 4] = [0, 250, 1000, 5000];

#[derive(Default)]
struct Builder {
    nodes: Vec<Action>,
    required: Vec<usize>,
}

impl Builder {
    fn node(
        &mut self,
        name: impl Into<String>,
        ns: u64,
        flights: u32,
        inputs: Vec<usize>,
    ) -> usize {
        let index = self.nodes.len();
        let paths = if inputs.is_empty() {
            vec![]
        } else {
            vec![inputs]
        };
        self.nodes.push(Action {
            name: name.into(),
            ns,
            flights,
            paths,
        });
        index
    }

    fn require(&mut self, id: usize) -> usize {
        self.required.push(id);
        id
    }

    fn stream(&mut self, role: &str, pieces: &[Vec<usize>], size: u64) -> usize {
        let mut layer = vec![];
        for (i, stripe) in pieces.iter().enumerate() {
            let mut worker = None;
            for (j, &at) in stripe.iter().enumerate() {
                let wire = if role == "I" {
                    at
                } else {
                    self.node(format!("{role}.{i}.receive.{j}"), 0, 1, vec![at])
                };
                let mut deps = vec![wire];
                deps.extend(worker);
                worker = Some(self.node(
                    format!("{role}.{i}.piece.{j}"),
                    size.div_ceil(2) + 32,
                    0,
                    deps,
                ));
            }
            let digest = self.node(format!("{role}.{i}.sealed"), 128, 0, vec![worker.unwrap()]);
            layer.push(self.require(digest));
        }
        let mut depth = 0;
        while layer.len() > 1 {
            layer = layer
                .as_chunks::<2>()
                .0
                .iter()
                .enumerate()
                .map(|(i, pair)| {
                    self.node(format!("{role}.fold.{depth}.{i}"), 128, 0, pair.to_vec())
                })
                .collect();
            depth += 1;
        }
        self.require(layer[0])
    }
}

fn compile(arm: &str, k: usize, p: usize, skew: u64) -> Plan {
    let mut b = Builder::default();
    let size = 100000 / (k * p) as u64;
    let mut arrivals = vec![];
    if arm != "Resident" {
        for i in 0..k {
            let mut row = vec![];
            for j in 1..=p {
                let delay = if i == k - 1 && j == p { skew } else { 0 };
                row.push(b.node(
                    format!("source.{i}.{j}"),
                    j as u64 * size + delay,
                    0,
                    vec![],
                ));
            }
            arrivals.push(row);
        }
    }
    let issuer = match arm {
        "Serial" => {
            let scan = b.node("serial-scan-floor", 50000, 0, vec![]);
            let mut after = vec![scan];
            after.extend(arrivals.iter().flatten().copied());
            let id = b.node("serial-issuer", 0, 0, after);
            b.require(id)
        }
        "Known" | "Resident" => {
            let id = b.node("prebound", 0, 0, vec![]);
            b.require(id)
        }
        _ => b.stream("I", &arrivals, size),
    };
    let [a, z] = ["A", "B"].map(|owner| {
        if arm == "Resident" {
            let pinned = b.node(format!("{owner}.pinned"), 0, 0, vec![]);
            b.require(pinned)
        } else {
            b.stream(owner, &arrivals, size)
        }
    });
    let checks = if arm == "Joined" {
        let x = b.node("return-A", 0, 1, vec![a]);
        let y = b.node("return-B", 0, 1, vec![z]);
        let compare = b.node("approve", 160, 0, vec![issuer, x, y]);
        vec![
            b.node("A.permit", 0, 1, vec![compare]),
            b.node("B.permit", 0, 1, vec![compare]),
        ]
    } else {
        let work = if arm == "Resident" { 352 } else { 160 };
        let left = b.node("I.to.A", 0, 1, vec![issuer]);
        let right = b.node("I.to.B", 0, 1, vec![issuer]);
        vec![
            b.node("A.compare", work, 0, vec![a, left]),
            b.node("B.compare", work, 0, vec![z, right]),
        ]
    };
    b.required.extend(&checks);
    b.node("eligible", 0, 0, checks);
    Plan {
        schema: "qoredb-goals/gate-space/v1".into(),
        task: TaskKey::new("qoredb.multi-pb", "streamed-owner-coverage"),
        limit_ns: 13896,
        probe_ns: 250,
        nodes: b.nodes,
        required: b.required,
        disabled: vec![],
    }
}

fn exercise(out: &Path, id: usize, arm: &str, k: usize, p: usize, skew: u64) -> Result<Value> {
    let plan = compile(arm, k, p, skew);
    let bytes = serde_json::to_vec(&plan)?;
    let report = gate_space::search(&bytes)?;
    if report.bypass.is_some() || report.unbounded {
        return Err("invalid release graph".into());
    }
    let mut times = vec![];
    for flight in FLIGHTS {
        let path = plan.at(flight)?.ok_or("blocked graph")?;
        times.push(path.end_ns);
    }
    let last = plan.nodes.len() - 1;
    let mut bad = plan.clone();
    bad.disabled.push(plan.required[0]);
    if bad.at(0)?.is_some() {
        return Err("missing prerequisite did not close the gate".into());
    }
    bad.disabled.clear();
    let side = bad.nodes[last].paths[0][0];
    bad.nodes[last].paths.push(vec![side]);
    let bypass = gate_space::search(&serde_json::to_vec(&bad)?)?
        .bypass
        .ok_or("missed bypass")?;
    let serial = if arm == "Serial" { 50000 } else { 0 };
    let work = |site: &str| {
        plan.nodes
            .iter()
            .filter(|v| v.name.starts_with(site) && !v.name.ends_with(".compare"))
            .map(|v| v.ns)
            .sum::<u64>()
    };
    let summary = json!({"id":id,"arm":arm,"k":k,"pieces":p,"skew":skew,
        "active_ns":[work("I.")+serial,work("A."),work("B.")],
        "times":times,"limit":report.best.as_ref().map(|w|w.propagation_ns),
        "facts":plan.required.len(),"nodes":plan.nodes.len(),"omitted":bypass.omitted,
        "plan_sha256":report.plan_sha256});
    let data = serde_json::to_vec(&(plan, report, bypass))?;
    fs::write(out.join(format!("{id}.json")), &data)?;
    let mut row = summary;
    row["proof_sha256"] = json!(sha256_hex(&data));
    Ok(row)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [dir] = args.as_slice() else {
        return Err("usage: ingress-paths FRESH_DIR".into());
    };
    let spec: Value = serde_json::from_slice(SPEC)?;
    if spec["arms"] != json!(ARMS) || spec["flights_ns"] != json!(FLIGHTS) {
        return Err("wrong grid".into());
    }
    let out = Path::new(dir);
    fs::create_dir(out)?;
    let mut rows = vec![];
    for k in [4, 8, 16, 32] {
        for pieces in [1, 5, 25] {
            for skew in [0, 1000] {
                for arm in ARMS {
                    rows.push(exercise(out, rows.len(), arm, k, pieces, skew)?);
                }
            }
        }
    }
    println!(
        "{}",
        json!({"schema":"qoredb-ingress/paths/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(SPEC),"rows":rows})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_missing_owner_leaf_or_targeted_late_fragment_is_optional() {
        for name in ["Joined", "Local", "Log", "Known", "Serial"] {
            let mut p = compile(name, 8, 5, 0);
            for i in 0..p.nodes.len() {
                p.disabled = vec![i];
                assert!(p.at(0).unwrap().is_none(), "omitted {}", p.nodes[i].name);
            }
        }
    }
}
