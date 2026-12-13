//! Round-trip every claimed access equation against a separately reduced dual basis.
use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    read_space::{self, Plan, Report},
};
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn mul(a: u8, b: u8) -> u8 {
    let mut p = 0u16;
    for bit in 0..8 {
        if a & (1 << bit) != 0 {
            p ^= u16::from(b) << bit;
        }
    }
    for bit in (8..15).rev() {
        if p & (1 << bit) != 0 {
            p ^= 285 << (bit - 8);
        }
    }
    p as u8
}

fn pair_mask(a: u8, b: u8) -> u8 {
    (1 << a) | (1 << b)
}

fn plan(name: &str) -> Plan {
    let (n, m) = if name == "Pair4" {
        (4u8, 1usize)
    } else {
        (8, 16)
    };
    let mut checks = vec![vec![0; n as usize * m]; if n == 4 { 2 } else { 3 * m }];
    for i in 0..n as usize {
        let lambda = 2 * i as u8;
        for r in 0..m {
            let col = i * m + r;
            checks[r][col] = 1;
            checks[m + r][col] = lambda;
            if n == 8 {
                checks[2 * m + r][col] = mul(lambda, lambda);
                if name == "Array8" && (r >> (i / 2)) & 1 == i & 1 {
                    checks[m + r][col ^ (1 << (i / 2))] = 1;
                }
            }
        }
    }
    if n == 4 {
        checks = vec![vec![1, 1, 1, 1], vec![1, 2, 3, 4]];
    }
    let mut outages = vec![];
    for i in 0..n {
        for j in 0..i {
            outages.push(pair_mask(i, j));
        }
    }
    if n == 8 {
        for i in 0..4 {
            for j in 0..i {
                outages.push((3 << (2 * i)) | (3 << (2 * j)));
            }
        }
    }
    Plan {
        schema: "qoredb-goals/read-space/v1".into(),
        task: TaskKey::new("qoredb.multi-pb", "cold-topology-access"),
        nodes: n,
        packets: m as u8,
        checks,
        outages,
    }
}

struct Dual(Vec<Option<Vec<u8>>>);

impl Dual {
    fn eliminate(&self, v: &mut [u8]) -> bool {
        for col in (0..v.len()).rev() {
            let c = v[col];
            if c == 0 {
                continue;
            }
            let Some(pivot) = self.0[col].as_ref() else {
                return false;
            };
            for i in 0..=col {
                v[i] ^= mul(c, pivot[i]);
            }
        }
        true
    }

    fn build(p: &Plan) -> Self {
        let mut basis = Self(vec![None; p.checks[0].len()]);
        for mut row in p.checks.clone() {
            basis.eliminate(&mut row);
            let i = row.iter().rposition(|&x| x != 0).unwrap();
            let inverse = (1..=255).find(|&v| mul(v, row[i]) == 1).unwrap();
            for v in &mut row {
                *v = mul(*v, inverse);
            }
            basis.0[i] = Some(row);
        }
        basis
    }
}

fn check(p: &Plan, r: &Report) -> Result<(usize, usize, usize)> {
    let dual = Dual::build(p);
    let m = usize::from(p.packets);
    let mut direct = 0;
    let mut degraded = 0;
    let mut proofs = 0;
    for loss in &r.losses {
        let group = loss.missing.count_ones() == 4;
        if group != loss.ambiguity.is_some() {
            return Err("wrong survivor verdict".into());
        }
        if let Some(v) = &loss.ambiguity
            && (!v.iter().take(5 * m).any(|&x| x != 0)
                || v.iter()
                    .enumerate()
                    .any(|(i, &x)| x != 0 && loss.missing & (1 << (i / m)) == 0)
                || p.checks
                    .iter()
                    .any(|h| h.iter().zip(v).fold(0, |sum, (&a, &b)| sum ^ mul(a, b)) != 0))
        {
            return Err("not a kernel witness".into());
        }
        for (i, entry) in loss.reads.iter().enumerate() {
            let absent = loss.missing & (1 << (i / m)) != 0;
            if (group && absent) != entry.is_none() {
                return Err("wrong point availability".into());
            }
            if let Some(recipe) = entry {
                let mut relation = vec![0; p.checks[0].len()];
                relation[i] = 1;
                let mut helpers = 0u8;
                for &(col, c) in &recipe.terms {
                    let z = usize::from(col) / m;
                    if c == 0 || loss.missing & (1 << z) != 0 {
                        return Err("absent helper".into());
                    }
                    relation[usize::from(col)] ^= c;
                    helpers |= 1 << z;
                }
                if !dual.eliminate(&mut relation)
                    || !recipe.exact()
                    || helpers.count_ones() != u32::from(recipe.lower)
                {
                    return Err("invalid or unproven raw access".into());
                }
                proofs += 1;
                if !group {
                    if absent {
                        degraded += 1;
                    } else {
                        direct += 1;
                    }
                }
            }
        }
    }
    Ok((direct, degraded, proofs))
}

fn study(dir: &Path, name: &str) -> Result<Value> {
    let p = plan(name);
    let bytes = serde_json::to_vec(&p)?;
    let report = read_space::search(&bytes)?;
    let (direct, degraded, checked) = check(&p, &report)?;
    let mut counts = vec![];
    let mut removed = 0;
    for loss in &report.losses {
        if loss.ambiguity.is_some() {
            removed += 1;
            continue;
        }
        let points: Vec<_> = loss
            .reads
            .iter()
            .map(|r| r.as_ref().unwrap().lower)
            .collect();
        counts.push(json!({"missing":loss.missing,"points":points}));
    }
    let report_bytes = serde_json::to_vec(&report)?;
    fs::write(dir.join(format!("{name}.json")), &bytes)?;
    fs::write(dir.join(format!("{name}.report.json")), &report_bytes)?;
    Ok(
        json!({"layout":name,"bases":report.bases,"required":report.required,"direct":direct,
        "degraded":degraded,"checked":checked,"ambiguous_groups":removed,"counts":counts,
        "plan":report.plan_sha256,"report":sha256_hex(&report_bytes)}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [out] = args.as_slice() else {
        return Err("usage: topology-access FRESH_DIR".into());
    };
    let dir = Path::new(out);
    fs::create_dir(dir)?;
    let mut rows = vec![];
    for name in ["Pair4", "Scalar8", "Array8"] {
        rows.push(study(dir, name)?);
    }
    println!(
        "{}",
        json!({"schema":"qoredb-topology/access/v1","plan_sha256":sha256_hex(SPEC),
        "qualification_evidence":false,"rows":rows})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn altered_read_coefficient_disagrees_with_dual() {
        let p = plan("Pair4");
        let mut r = read_space::search(&serde_json::to_vec(&p).unwrap()).unwrap();
        check(&p, &r).unwrap();
        r.losses[0].reads[0].as_mut().unwrap().terms[0].1 ^= 2;
        assert!(check(&p, &r).is_err());
    }
}
