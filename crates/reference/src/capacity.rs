//! Measured, open-loop Native service. All data and stores are disposable.
mod bill;
mod cross;
mod lifecycle;
mod meter;
mod probes;
mod retry;
mod span;
pub use span::study;

use crate::{Result, encode, mkdir, sha, write};
use bill::Bill;
use cross::Arm;
use lifecycle::Record;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

const PLAN: &[u8] = include_bytes!("../../../docs/research/capacity-plan.json");
const NOTE: &[u8] = include_bytes!("../../../docs/research/capacity-protocol.md");
const PERIODS: [u64; 8] = [200000, 125000, 80000, 60000, 50000, 40000, 30000, 20000];
const DEPTHS: [u64; 2] = [0, 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    #[serde(default, skip_serializing_if = "Arm::native")]
    arm: Arm,
    warm: u64,
    period_us: u64,
    groups: u64,
    repeat: u64,
}
impl Case {
    fn width(self) -> u64 {
        if self.arm.pair() { 8 } else { 4 }
    }
    fn start(self) -> u64 {
        24 + 4 * self.warm
    }
    fn end(self) -> u64 {
        self.start() + self.width() * self.groups
    }
    fn period(self) -> u64 {
        1000 * self.period_us
    }
    fn validate(self) -> Result<()> {
        if !(1000..=500000).contains(&self.period_us)
            || !(4..=120).contains(&self.groups)
            || self.warm > 120 - self.groups
            || self.arm.pair() && (self.warm != 0 || self.groups > 60)
            || self.repeat > 2
        {
            return Err("period must be 1000..500000 us, groups 4..120, total including warm-up at most 120".into());
        }
        Ok(())
    }
    fn name(self) -> String {
        format!(
            "{}g{}-w{}-p{}-r{}",
            self.arm.prefix(),
            self.groups,
            self.warm,
            self.period_us,
            self.repeat
        )
    }
}

fn grid() -> Vec<Case> {
    let mut out = vec![];
    for (repeat, order) in [
        [0, 1, 2, 3, 4, 5, 6, 7],
        [7, 6, 5, 4, 3, 2, 1, 0],
        [3, 4, 2, 5, 1, 6, 0, 7],
    ]
    .into_iter()
    .enumerate()
    {
        for i in order {
            for j in 0..2 {
                out.push(Case {
                    arm: Arm::Native,
                    warm: DEPTHS[(repeat + i + j) % 2],
                    period_us: PERIODS[i],
                    groups: 32,
                    repeat: repeat as u64,
                });
            }
        }
    }
    out
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Crossing {
    warm: u64,
    criterion: String,
    contiguous_us: Option<u64>,
    fastest_all_us: Option<u64>,
    fastest_single_us: Option<u64>,
    passes: [usize; 8],
}

fn crossings(records: &[Record]) -> Vec<Crossing> {
    let mut result = vec![];
    for warm in DEPTHS {
        for criterion in ["deadline", "reserve", "busy"] {
            let passes = PERIODS.map(|p| {
                records
                    .iter()
                    .filter(|row| {
                        row.case.warm == warm
                            && row.case.groups == 32
                            && row.case.period_us == p
                            && match criterion {
                                "reserve" => row.bill.reserved,
                                "busy" => row.bill.busy_fit,
                                _ => row.bill.deadline_fit,
                            }
                    })
                    .count()
            });
            let prefix = passes.iter().take_while(|&&n| n == 3).count();
            result.push(Crossing {
                warm,
                criterion: criterion.into(),
                passes,
                contiguous_us: prefix.checked_sub(1).map(|i| PERIODS[i]),
                fastest_all_us: passes.iter().rposition(|&n| n == 3).map(|i| PERIODS[i]),
                fastest_single_us: passes.iter().rposition(|&n| n > 0).map(|i| PERIODS[i]),
            });
        }
    }
    result
}

fn long(rows: &[Crossing]) -> [Case; 2] {
    let count = rows
        .iter()
        .filter(|row| row.criterion == "reserve")
        .map(|row| row.passes.iter().take_while(|&&n| n == 3).count())
        .min()
        .unwrap_or(0);
    let i = count.saturating_sub(1).min(6);
    [i, i + 1].map(|j| Case {
        arm: Arm::Native,
        warm: 0,
        period_us: PERIODS[j],
        groups: 96,
        repeat: 0,
    })
}

fn verify_grid(rows: &[Record], kind: &str) -> Result<Vec<Crossing>> {
    for r in rows {
        r.case.validate()?;
    }
    let summary = crossings(rows);
    match kind {
        "sample" if rows.len() == 1 && rows[0].case.repeat == 0 && rows[0].case.arm.native() => {
            return Ok(vec![]);
        }
        "cross" if rows.iter().map(|r| r.case).eq(cross::cases()) => {}
        "span" if rows.iter().map(|r| r.case).eq(span::cases()) => {}
        "native"
            if rows
                .iter()
                .map(|r| r.case)
                .eq(grid().into_iter().chain(long(&summary))) => {}
        _ => return Err("incomplete capacity staircase".into()),
    }
    let mut seen = BTreeMap::new();
    for r in rows {
        let signature = (&r.head, &r.history, &r.answers, &r.validation);
        if seen
            .insert((r.case.warm, r.case.groups), signature)
            .is_some_and(|v| v != signature)
        {
            return Err("load changed logical answers".into());
        }
    }
    Ok(if kind == "native" { summary } else { vec![] })
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet {
    schema: String,
    plan_sha256: String,
    protocol_sha256: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comparison: Option<cross::Binding>,
    qualification_evidence: bool,
    kind: String,
    prefix: String,
    rows: Vec<Record>,
    crossings: Vec<Crossing>,
}

pub fn run(root: &Path, sample: Option<[u64; 3]>) -> Result<Value> {
    let (kind, tests) = match sample {
        Some([period_us, groups, warm]) => (
            "sample",
            vec![Case {
                arm: Arm::Native,
                period_us,
                groups,
                warm,
                repeat: 0,
            }],
        ),
        None => ("native", grid()),
    };
    for case in &tests {
        case.validate()?;
    }
    mkdir(root)?;
    let seeds = lifecycle::establish(root, tests.iter().map(|c| c.warm).max().unwrap())?;
    write(&root.join("prefix.json"), &seeds)?;
    let mut rows = vec![];
    for task in tests {
        rows.push(lifecycle::measure(root, &seeds, task)?);
    }
    if kind == "native" {
        for task in long(&crossings(&rows)) {
            rows.push(lifecycle::measure(root, &seeds, task)?);
        }
    }
    publish(root, &seeds, kind, rows, None)
}

pub use cross::compare;

fn publish(
    root: &Path,
    seeds: &lifecycle::Seeds,
    kind: &str,
    rows: Vec<Record>,
    comparison: Option<cross::Binding>,
) -> Result<Value> {
    let crossings = verify_grid(&rows, kind)?;
    let packet = Packet {
        schema: "qoredb-capacity/record/v1".into(),
        plan_sha256: sha(if kind == "span" { span::PLAN } else { PLAN }),
        protocol_sha256: sha(if kind == "span" { span::NOTE } else { NOTE }),
        comparison,
        qualification_evidence: false,
        kind: kind.into(),
        prefix: sha(&encode(seeds)?),
        rows,
        crossings,
    };
    write(&root.join("capacity.json"), &packet)?;
    Ok(
        json!({"sha256":sha(&encode(&packet)?),"kind":kind,"cells":packet.rows.len(),
        "crossings":packet.crossings,"qualification_evidence":false}),
    )
}

fn load(root: &Path, pin: &str) -> Result<(Packet, lifecycle::Seeds)> {
    let data: Packet = pinned(
        &root.join("capacity.json"),
        pin,
        "untrusted capacity digest",
    )?;
    if data.schema != "qoredb-capacity/record/v1"
        || data.qualification_evidence
        || data.plan_sha256
            != sha(if data.kind == "span" {
                span::PLAN
            } else {
                PLAN
            })
        || data.protocol_sha256
            != sha(if data.kind == "span" {
                span::NOTE
            } else {
                NOTE
            })
        || !cross::bound(&data)
        || data.crossings != verify_grid(&data.rows, &data.kind)?
    {
        return Err("wrong benchmark plan or decisions".into());
    }
    let seeds = pinned(
        &root.join("prefix.json"),
        &data.prefix,
        "changed capacity prefix",
    )?;
    Ok((data, seeds))
}

fn pinned<T: serde::de::DeserializeOwned>(path: &Path, pin: &str, error: &str) -> Result<T> {
    if fs::metadata(path).map_err(|e| e.to_string())?.len() > 16 * 1024 * 1024 {
        return Err("oversized evidence".into());
    }
    let raw = fs::read(path).map_err(|e| e.to_string())?;
    if sha(&raw) != pin {
        return Err(error.into());
    }
    serde_json::from_slice(&raw).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn verify(root: &Path, pin: &str, scratch: &Path) -> Result<Value> {
    crate::joint::outside(root, scratch)?;
    let (data, seeds) = load(root, pin)?;
    seeds.verify(root)?;
    mkdir(scratch)?;
    let mut costs = vec![];
    let mut retry = retry::Replay::default();
    for row in &data.rows {
        costs.push(lifecycle::audit(root, &seeds, row, scratch, &mut retry)?);
    }
    write(&scratch.join("recovery.json"), &costs)?;
    Ok(
        json!({"ok":true,"sha256":pin,"qualification_evidence":false,"restored":data.rows.len(),"certified_retries":retry.count(),
        "groups":data.rows.iter().map(|r|r.case.groups).sum::<u64>(),"crossings":data.crossings}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn order_is_counterbalanced() {
        let all = grid();
        assert_eq!(all.len(), 48);
        let names: std::collections::BTreeSet<_> = all.iter().map(|c| c.name()).collect();
        assert_eq!(names.len(), 48);
        for i in 0..16 {
            assert_eq!(all[i].period(), all[31 - i].period());
            assert_eq!(all[i].warm, all[31 - i].warm);
        }
    }
    #[test]
    fn a_noncontiguous_fit_cannot_raise_the_confirmation_rate() {
        let r = Crossing {
            criterion: "reserve".into(),
            warm: 0,
            contiguous_us: None,
            fastest_all_us: None,
            fastest_single_us: None,
            passes: [3, 3, 2, 3, 0, 0, 0, 0],
        };
        assert_eq!(long(&[r]).map(|c| c.period_us), [125000, 80000]);
        assert_eq!(long(&[]).map(|c| c.period_us), [200000, 125000]);
    }
}
