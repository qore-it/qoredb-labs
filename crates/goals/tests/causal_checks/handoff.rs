//! Independent declarative model of the D072 rotating-pair handoff.
use super::handoff_expected::expected;
use super::handoff_witness::validate_witness;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub(super) const PAIRS: [u8; 3] = [3, 5, 6];
pub(super) const CUTS: [&str; 9] = [
    "entry",
    "early_copy",
    "first_vote",
    "middle_copy",
    "pair_vote",
    "late_copy",
    "one_application",
    "two_applications",
    "terminal",
];
pub(super) const CHOICES: [(&str, usize); 4] =
    [("before", 1), ("between", 3), ("after", 5), ("omit", 9)];

#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Disk {
    pub(super) parent: u8,
    pub(super) term: u8,
    pub(super) value: u8,
    pub(super) closed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Case {
    pub(super) old: u8,
    pub(super) new: u8,
    pub(super) first: u8,
    pub(super) parent: u8,
    pub(super) candidate: u8,
    pub(super) rival: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Snap {
    pub(super) case: Case,
    pub(super) cut: usize,
    pub(super) survivors: u8,
    pub(super) disk: [Disk; 3],
    pub(super) recovery: u8,
    pub(super) debt: [u8; 3],
}

fn member(bit: u8) -> usize {
    bit.trailing_zeros() as usize
}

fn base_case(old: u8, new: u8, first: u8, parent: u8, candidate: u8, rival: bool) -> Case {
    Case {
        old,
        new,
        first,
        parent,
        candidate,
        rival,
    }
}

pub(super) fn menus() -> Vec<Case> {
    let mut cases = vec![];
    for old in PAIRS {
        for new in PAIRS.into_iter().filter(|p| *p != old) {
            for first in [old & new, new & !old] {
                for parent in [1, 2] {
                    for candidate in [1, 2] {
                        for rival in [false, true] {
                            cases.push(base_case(old, new, first, parent, candidate, rival));
                        }
                    }
                }
            }
        }
    }
    cases
}

/// Declarative durable prefix: each member's state is a pure function of the case,
/// predecessor install cut and current cut. No incremental mutation is replayed.
pub(super) fn durable(case: Case, install: usize, cut: usize) -> Result<[Disk; 3], String> {
    let leaving = member(case.old & !case.new);
    let joining = member(case.new & !case.old);
    let first = member(case.first);
    let second = member(case.first ^ case.new);
    if first == second || first == leaving || second == leaving {
        return Err("vote target outside joining pair".into());
    }
    let mut disk = [Disk::default(); 3];
    for (i, d) in disk.iter_mut().enumerate() {
        let bit = 1u8 << i;
        let was_old = case.old & bit != 0;
        let will_join = case.new & bit != 0;
        let parent_installed = was_old || (i == joining && install < CUTS.len() && cut >= install);
        d.parent = if parent_installed { case.parent } else { 0 };
        d.closed = will_join && cut >= 8;
        let accepted = if i == leaving && case.rival {
            Some((2, 3 - case.candidate))
        } else if (i == first && cut >= 2) || (i == second && cut >= 4) {
            Some((3, case.candidate))
        } else {
            None
        };
        if let Some((term, value)) = accepted {
            d.term = term;
            d.value = value;
        }
    }
    Ok(disk)
}

fn visible(mask: u8, i: usize) -> bool {
    mask & (1 << i) != 0
}

pub(super) fn observe(
    case: Case,
    cut: usize,
    survivors: u8,
    disk: [Disk; 3],
) -> Result<Snap, String> {
    let (mut term, mut recovery) = (0u8, 0u8);
    for (i, d) in disk
        .iter()
        .enumerate()
        .filter(|(i, _)| visible(survivors, *i))
    {
        if d.term == term && d.value != recovery {
            return Err("split acceptance in one term".into());
        }
        if d.term > term {
            term = d.term;
            recovery = d.value;
        }
        let bit = 1u8 << i;
        if !(d.parent == 0 || d.parent == case.parent) {
            return Err("wrong installed prefix".into());
        }
        if d.closed && !(d.value == case.candidate && case.new & bit != 0) {
            return Err("unselected seal".into());
        }
    }
    if cut >= 4 && recovery != case.candidate {
        return Err("recovery lost a chosen value".into());
    }
    // Pending, adoption and fetch are disjoint position masks; missing uses
    // positions 0..8, both adopted and fetched entries occupy 8..16.
    let debt = std::array::from_fn(|i| {
        if !visible(survivors, i) {
            return 0;
        }
        let d = disk[i];
        let missing = if d.parent == 0 { 0x00ffu16 } else { 0 };
        let adopt = if recovery != 0 && !d.closed {
            0xff00
        } else {
            0
        };
        let fetch = if recovery != 0 && d.value != recovery {
            0xff00
        } else {
            0
        };
        (missing | adopt | fetch).count_ones() as u8
    });
    Ok(Snap {
        case,
        cut,
        survivors,
        disk,
        recovery,
        debt,
    })
}

pub(super) fn advance(case: Case, install: usize) -> Result<Vec<Snap>, String> {
    let mut rows = Vec::with_capacity(CUTS.len() * PAIRS.len());
    for cut in 0..CUTS.len() {
        let disk = durable(case, install, cut)?;
        for survivors in PAIRS {
            rows.push(observe(case, cut, survivors, disk)?);
        }
    }
    Ok(rows)
}

fn disk_json(d: &Disk) -> Value {
    json!({"parent":d.parent,"term":d.term,"value":d.value,"closed":d.closed})
}

pub(super) fn snap_json(s: &Snap) -> Value {
    let c = s.case;
    json!({
        "case": {"old":c.old,"new":c.new,"first":c.first,"parent":c.parent,
            "candidate":c.candidate,"rival":c.rival},
        "cut": s.cut, "survivors": s.survivors,
        "disk": [disk_json(&s.disk[0]), disk_json(&s.disk[1]), disk_json(&s.disk[2])],
        "recovery": s.recovery, "debt": s.debt,
    })
}

pub(super) fn max_debt(s: &Snap) -> u8 {
    *s.debt.iter().max().expect("three members")
}

pub(super) fn missing(s: &Snap) -> bool {
    s.disk.iter().any(|d| d.term == 3 && d.parent == 0)
}

fn project(s: &Snap, fields: u8) -> [u8; 10] {
    let mut key = [0u8; 10];
    key[0] = s.survivors;
    for (i, d) in s.disk.iter().enumerate() {
        if !visible(s.survivors, i) {
            continue;
        }
        key[1 + 3 * i] = if fields & 1 != 0 {
            d.parent
        } else {
            u8::from(d.parent != 0)
        };
        key[2 + 3 * i] = if fields & 2 != 0 {
            d.term
        } else {
            u8::from(d.term != 0)
        };
        key[3 + 3 * i] = if fields & 4 != 0 {
            d.value
        } else {
            u8::from(d.value != 0)
        };
    }
    key
}

pub(super) fn distinguish(rows: &[Snap], fields: u8) -> Value {
    let mut seen: BTreeMap<[u8; 10], Snap> = BTreeMap::new();
    let mut incompatible = 0u64;
    let mut first: Option<Value> = None;
    for &s in rows {
        let key = project(&s, fields);
        let prior = *seen.entry(key).or_insert(s);
        let conflict =
            (prior.case.parent, prior.case.candidate) != (s.case.parent, s.case.candidate);
        if conflict {
            incompatible += 1;
            if first.is_none() {
                first = Some(json!({
                    "observation": key,
                    "left": snap_json(&prior),
                    "right": snap_json(&s),
                }));
            }
        }
    }
    json!({
        "fields": fields,
        "classes": seen.len(),
        "incompatible": incompatible,
        "first": first,
    })
}

pub(super) fn validate(actual: &Value) -> Result<usize, String> {
    let exp = expected()?;
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(actual["cases"].as_u64() == Some(96), "handoff cases");
    ck!(actual["cuts"] == json!(CUTS), "handoff cuts");
    ck!(
        actual["field_bits"] == json!(["parent", "term", "value"]),
        "handoff fields"
    );
    ck!(
        actual["limits"].as_array().is_some_and(|v| v.len() == 2),
        "handoff limits"
    );
    ck!(
        actual["admitted"].as_bool() == Some(true),
        "handoff admitted"
    );
    ck!(
        actual["forced"].as_u64() == Some(exp.required.len() as u64),
        "handoff forced count"
    );
    ck!(exp.required.len() == 1440, "independent forced count");
    let schedules = actual["schedules"].as_array().ok_or("missing schedules")?;
    ck!(
        schedules.len() == 4 && exp.schedules.len() == 4,
        "schedule count"
    );
    for (index, want) in exp.schedules.iter().enumerate() {
        let got = schedules.get(index).ok_or("missing schedule")?;
        for key in [
            "handoff",
            "total",
            "recovered",
            "unavailable",
            "fenced_by_cut",
            "unready",
            "post_vote_peak",
            "post_vote_failures",
            "matched_majorities",
            "safe",
            "first_failure",
        ] {
            ck!(
                got.get(key) == want.get(key),
                "schedule {index} field {key}"
            );
        }
        let fenced = got["fenced_by_cut"]
            .as_array()
            .ok_or("missing fence counts")?;
        ck!(fenced.len() == 9, "schedule {index} fence length");
        for (cut, value) in fenced.iter().enumerate() {
            let n = value.as_u64().ok_or("non-integer fence count")?;
            let want_n = want["fenced_by_cut"][cut].as_u64().unwrap();
            ck!(n == want_n, "schedule {index} cut {cut} fence count");
        }
        if index == 0 {
            ck!(got["safe"].as_bool() == Some(true), "before schedule safe");
            ck!(got["first_failure"].is_null(), "safe schedule witness");
            ck!(
                got["matched_majorities"] == json!(1440),
                "before matched majorities"
            );
            ck!(got["fenced_by_cut"][0] == json!(48), "entry fence count");
        } else {
            ck!(
                got["safe"].as_bool() == Some(false),
                "unsafe schedule {index}"
            );
            ck!(
                got["post_vote_peak"] == json!(16),
                "unsafe schedule {index} peak"
            );
            let witness = got.get("first_failure").ok_or("missing first failure")?;
            let parsed = validate_witness(witness, CHOICES[index].1)?;
            ck!(
                parsed.cut >= 2,
                "schedule {index} failure starts after voting"
            );
            ck!(
                missing(&parsed) || max_debt(&parsed) > 8,
                "schedule {index} witness cost"
            );
        }
    }
    let projections = actual["projections"]
        .as_array()
        .ok_or("missing projections")?;
    ck!(
        projections.len() == 8 && exp.projections.len() == 8,
        "projection count"
    );
    let mut candidate_conflicts = 0usize;
    let mut parent_conflicts = 0usize;
    for (mask, want) in exp.projections.iter().enumerate() {
        let got = projections.get(mask).ok_or("missing projection")?;
        for key in ["fields", "classes", "incompatible", "first"] {
            ck!(
                got.get(key) == want.get(key),
                "projection {mask} field {key}"
            );
        }
        ck!(
            got["fields"].as_u64() == Some(mask as u64),
            "projection {mask} bits"
        );
        let incompatible = got["incompatible"].as_u64().unwrap_or(0);
        if mask < 7 {
            ck!(incompatible > 0, "projection {mask} hides no conflict");
            let first = got.get("first").ok_or("missing projection witness")?;
            let left = validate_witness(&first["left"], 1)?;
            let right = validate_witness(&first["right"], 1)?;
            let obs = first["observation"]
                .as_array()
                .ok_or("missing observation")?;
            ck!(obs.len() == 10, "projection {mask} observation length");
            let expected_obs = project(&left, mask as u8);
            ck!(
                obs.iter()
                    .enumerate()
                    .all(|(i, v)| v.as_u64() == Some(expected_obs[i] as u64)),
                "projection {mask} witness observation"
            );
            ck!(
                project(&right, mask as u8) == expected_obs,
                "projection {mask} witness keys differ"
            );
            ck!(
                (left.case.parent, left.case.candidate)
                    != (right.case.parent, right.case.candidate),
                "projection {mask} witness requirement"
            );
            if left.case.candidate != right.case.candidate {
                candidate_conflicts += 1;
            }
            if left.case.parent != right.case.parent {
                parent_conflicts += 1;
            }
            ck!(
                left.case.candidate != right.case.candidate
                    || left.case.parent != right.case.parent,
                "projection {mask} forced conflicting values"
            );
        } else {
            ck!(incompatible == 0, "complete projection ambiguous");
            ck!(got["first"].is_null(), "complete projection witness");
        }
    }
    ck!(
        candidate_conflicts > 0 && parent_conflicts > 0,
        "projection conflict coverage"
    );
    // Direct rival witness: old terms conflict with the new chosen value and
    // the joiner is still missing its predecessor at entry.
    let rival = base_case(3, 6, 2, 1, 2, true);
    let entry = observe(rival, 0, 5, durable(rival, 1, 0)?)?;
    ck!(
        (entry.recovery, entry.debt) == (1, [8, 0, 16]),
        "rival entry witness"
    );
    let copied = observe(rival, 1, 5, durable(rival, 1, 1)?)?;
    ck!(
        (copied.recovery, copied.debt) == (1, [8, 0, 8]),
        "rival copied witness"
    );
    let chosen = observe(rival, 4, 5, durable(rival, 1, 4)?)?;
    ck!(
        (chosen.recovery, chosen.debt) == (2, [8, 0, 8]),
        "rival chosen witness"
    );
    let terminal = observe(rival, 8, 5, durable(rival, 1, 8)?)?;
    ck!(terminal.debt == [8, 0, 0], "rival terminal witness");
    Ok(checks)
}
