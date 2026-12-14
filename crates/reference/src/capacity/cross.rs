use super::{Case, Packet, Result, grid, lifecycle, load, publish, sha};
use crate::{joint, mkdir, write};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fs, path::Path};

const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/capacity-cross.md");

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Arm {
    #[default]
    Native,
    Control,
    Pack,
    Tail,
    Both,
    Four,
    Eight,
    Log,
    Span,
}

impl Arm {
    pub(super) fn native(&self) -> bool {
        *self == Self::Native
    }
    pub(super) fn pack(self) -> bool {
        self.pair() || matches!(self, Self::Pack | Self::Both)
    }
    pub(super) fn tail(self) -> bool {
        self.pair() || matches!(self, Self::Tail | Self::Both)
    }
    pub(super) fn pair(self) -> bool {
        matches!(self, Self::Four | Self::Eight | Self::Log | Self::Span)
    }
    pub(super) fn prefix(self) -> String {
        if self.native() {
            String::new()
        } else {
            format!("{self:?}-")
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub source: String,
    pub design: String,
}

pub(super) fn bound(data: &Packet) -> bool {
    match &data.comparison {
        None => data.kind != "cross",
        Some(b) => {
            data.kind == "cross"
                && b.design == sha(PROTOCOL)
                && b.source.len() == 64
                && b.source.bytes().all(|c| c.is_ascii_hexdigit())
        }
    }
}

pub(super) fn cases() -> Vec<Case> {
    let mut cases: Vec<_> = grid()
        .into_iter()
        .filter(|c| matches!(c.period_us, 200000 | 80000 | 60000 | 50000))
        .collect();
    cases.push(Case {
        warm: 0,
        period_us: 125000,
        groups: 96,
        repeat: 0,
        arm: Arm::Native,
    });
    let mut out = vec![];
    let mut arms = [Arm::Control, Arm::Pack, Arm::Tail, Arm::Both];
    for c in cases {
        out.extend(arms.map(|arm| Case { arm, ..c }));
        arms.rotate_left(1);
    }
    out
}

pub fn compare(source: &Path, pin: &str, out: &Path) -> Result<Value> {
    joint::outside(source, out)?;
    let (original, seeds) = load(source, pin)?;
    if original.kind != "native" {
        return Err("comparison requires a full Native staircase".into());
    }
    seeds.verify(source)?;
    mkdir(out)?;
    for dir in ["start-0", "start-32"] {
        joint::copy(&source.join(dir), &out.join(dir))?;
    }
    fs::copy(source.join("subscriber.json"), out.join("subscriber.json"))
        .map_err(|e| e.to_string())?;
    write(&out.join("prefix.json"), &seeds)?;
    seeds.verify(out)?;
    let mut rows = vec![];
    for case in cases() {
        let row = lifecycle::measure(out, &seeds, case)?;
        let matched = original
            .rows
            .iter()
            .find(|r| r.case.groups == case.groups && r.case.warm == case.warm)
            .ok_or("missing Native comparison history")?;
        if row.head != matched.head
            || row.history != matched.history
            || row.answers != matched.answers
            || row.validation != matched.validation
        {
            return Err("different decisions or read identity under load".into());
        }
        rows.push(row);
    }
    publish(
        out,
        &seeds,
        "cross",
        rows,
        Some(Binding {
            source: pin.into(),
            design: sha(PROTOCOL),
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn same_history_and_balanced_order() {
        let rows = cases();
        assert_eq!(rows.len(), 100);
        let (groups, remainder) = rows.as_chunks::<4>();
        assert!(remainder.is_empty());
        for four in groups {
            for row in four {
                assert_eq!(row.period(), four[0].period());
                assert_eq!(row.start(), four[0].start());
                assert_eq!(row.end(), four[0].end());
            }
        }
        for slot in 0..4 {
            let arms: Vec<_> = groups[..24].iter().map(|x| x[slot].arm).collect();
            for arm in [Arm::Control, Arm::Pack, Arm::Tail, Arm::Both] {
                assert_eq!(arms.iter().filter(|&&a| a == arm).count(), 6);
            }
        }
    }
}
