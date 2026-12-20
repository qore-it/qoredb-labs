use super::programs::expected_programs;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const FEATURES: [&str; 10] = [
    "two_accepts",
    "matching_accepts",
    "two_applications",
    "matching_applications",
    "read_majority",
    "term",
    "head",
    "policy",
    "actor_branch",
    "coverage",
];
const CUT_ORDER: [&str; 7] = [
    "before",
    "one_vote",
    "pair_vote",
    "late_proof",
    "one_application",
    "pair_application",
    "drain_or_continue",
];
const LIMITS: [&str; 2] = [
    "Issue on one fixed pair per trace. A member 16 or 24 positions behind is fenced, not repaired.",
    "Cuts assume atomic recovery of the old or new frame. Durability, fencing and liveness are not proved by enumeration.",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct World {
    votes: u8,
    other: u8,
    applied: u8,
    replies: u8,
    checks: u8,
}
impl World {
    fn signature(&self) -> usize {
        let flags = [
            (self.votes | self.other).count_ones() >= 2,
            self.votes.count_ones() >= 2,
            self.applied.count_ones() >= 2,
            (self.applied & self.votes).count_ones() >= 2,
            self.replies.count_ones() >= 2,
        ];
        let mut key = usize::from(self.checks) << 5;
        for (index, set) in flags.into_iter().enumerate() {
            if set {
                key |= 1 << index;
            }
        }
        key
    }
    fn answers(&self) -> [bool; 2] {
        fn pair(mask: u8) -> bool {
            (mask & 7).count_ones() >= 2
        }
        let ack = pair(self.votes) && pair(self.applied & self.votes);
        [ack, ack && pair(self.replies) && self.checks == 31]
    }
    fn valid(&self) -> bool {
        self.votes < 8
            && self.other < 8
            && self.applied < 8
            && self.replies < 8
            && self.checks < 32
            && self.votes & self.other == 0
            && self.applied & !(self.votes | self.other) == 0
    }
}

#[derive(Clone, Copy)]
struct WorldData {
    signature: usize,
    answer: u8,
}
fn encode_answers(a: [bool; 2]) -> u8 {
    u8::from(a[0]) | (u8::from(a[1]) << 1)
}

fn build_worlds() -> Result<Vec<WorldData>, String> {
    let mut all = Vec::with_capacity(125 * 8 * 32);
    let mut seen = BTreeSet::new();
    for a in 0..5u8 {
        for b in 0..5u8 {
            for c in 0..5u8 {
                let states = [a, b, c];
                let (mut votes, mut other, mut applied) = (0u8, 0u8, 0u8);
                for (index, state) in states.into_iter().enumerate() {
                    let bit = 1u8 << index;
                    match state {
                        0 => {}
                        1 => votes |= bit,
                        2 => {
                            votes |= bit;
                            applied |= bit;
                        }
                        3 => other |= bit,
                        4 => {
                            other |= bit;
                            applied |= bit;
                        }
                        _ => return Err("bad voter state".into()),
                    }
                }
                for replies in 0..8u8 {
                    for checks in 0..32u8 {
                        let world = World {
                            votes,
                            other,
                            applied,
                            replies,
                            checks,
                        };
                        if !world.valid() || !seen.insert(world) {
                            return Err("invalid or duplicate release world".into());
                        }
                        all.push(WorldData {
                            signature: world.signature(),
                            answer: encode_answers(world.answers()),
                        });
                    }
                }
            }
        }
    }
    if all.len() != 32_000 {
        return Err("changed release world count".into());
    }
    Ok(all)
}

fn has_witness(worlds: &[WorldData], mask: usize) -> bool {
    let mut seen = [0u8; 1024];
    for row in worlds {
        let key = row.signature & mask;
        let slot = &mut seen[key];
        if *slot == 0 {
            *slot = row.answer + 1;
        } else if *slot - 1 != row.answer {
            return true;
        }
    }
    false
}

fn sorted_masks() -> Vec<usize> {
    let mut masks: Vec<usize> = (0usize..1024).collect();
    masks.sort_by_key(|mask| (mask.count_ones(), *mask));
    masks
}

fn kept_names(mask: usize) -> Vec<&'static str> {
    FEATURES
        .iter()
        .enumerate()
        .filter_map(|(index, name)| (mask & (1 << index) != 0).then_some(*name))
        .collect()
}

fn table_for(worlds: &[WorldData], mask: usize) -> Result<Vec<(u64, u8)>, String> {
    let mut table: BTreeMap<usize, u8> = BTreeMap::new();
    for row in worlds {
        let key = row.signature & mask;
        if let Some(old) = table.insert(key, row.answer)
            && old != row.answer
        {
            return Err("conflicting discriminator table".into());
        }
    }
    Ok(table
        .into_iter()
        .map(|(key, answer)| (key as u64, answer))
        .collect())
}

pub(crate) struct Expected {
    pub programs: Vec<Value>,
    pub safe: usize,
    pub worlds: usize,
    pub mask: usize,
    pub kept: Vec<&'static str>,
    pub table: Vec<(u64, u8)>,
    pub minimality_checks: usize,
    worlds_data: Vec<WorldData>,
}

pub(crate) fn build() -> Result<Expected, String> {
    let programs = expected_programs()?;
    let safe = programs
        .iter()
        .filter(|run| run["safe"].as_bool() == Some(true))
        .count();
    if programs.len() != 21 || safe != 5 {
        return Err("unexpected proof frontier".into());
    }
    let worlds = build_worlds()?;
    let masks = sorted_masks();
    let mask = *masks
        .iter()
        .find(|&&mask| !has_witness(&worlds, mask))
        .ok_or("no sufficient native observation set")?;
    let mut minimality_checks = 0usize;
    for &candidate in &masks {
        if candidate.count_ones() < mask.count_ones() {
            minimality_checks += 1;
            if !has_witness(&worlds, candidate) {
                return Err(format!("smaller projection {candidate} suffices"));
            }
        }
    }
    if has_witness(&worlds, mask) {
        return Err("chosen projection has a witness".into());
    }
    let kept = kept_names(mask);
    let table = table_for(&worlds, mask)?;
    if !table.iter().any(|(_, answer)| *answer == 3) {
        return Err("release guards refuse all work".into());
    }
    Ok(Expected {
        programs,
        safe,
        worlds: worlds.len(),
        mask,
        kept,
        table,
        minimality_checks,
        worlds_data: worlds,
    })
}

fn parse_world(value: &Value) -> Result<World, String> {
    let field = |key: &str| -> Result<u8, String> {
        value
            .get(key)
            .and_then(Value::as_u64)
            .and_then(|number| u8::try_from(number).ok())
            .ok_or_else(|| format!("invalid world field {key}"))
    };
    Ok(World {
        votes: field("votes")?,
        other: field("other")?,
        applied: field("applied")?,
        replies: field("replies")?,
        checks: field("checks")?,
    })
}

fn parse_answers(value: &Value) -> Option<u8> {
    let array = value.as_array()?;
    if array.len() != 2 {
        return None;
    }
    let first = array[0].as_bool()?;
    let second = array[1].as_bool()?;
    Some(u8::from(first) | (u8::from(second) << 1))
}

fn validate_release(release: &Value, exp: &Expected) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    ck!(
        release.get("worlds").and_then(Value::as_u64) == Some(exp.worlds as u64),
        "release worlds"
    );
    ck!(
        release.get("features") == Some(&json!(FEATURES)),
        "release features"
    );
    ck!(
        release.get("mask").and_then(Value::as_u64) == Some(exp.mask as u64),
        "release mask"
    );
    let kept = release
        .get("kept")
        .and_then(Value::as_array)
        .ok_or("missing release kept")?;
    ck!(
        kept.len() == exp.kept.len()
            && kept
                .iter()
                .zip(&exp.kept)
                .all(|(value, name)| value.as_str() == Some(*name)),
        "release kept projection"
    );
    let table = release
        .get("table")
        .and_then(Value::as_array)
        .ok_or("missing release table")?;
    ck!(table.len() == exp.table.len(), "release table size");
    for (index, row) in table.iter().enumerate() {
        let want = exp.table.get(index).ok_or("missing expected table row")?;
        let key = row.get(0).and_then(Value::as_u64);
        let answer = row.get(1).and_then(parse_answers);
        ck!(
            key == Some(want.0) && answer == Some(want.1),
            "release table row {index}"
        );
    }
    ck!(
        table
            .iter()
            .any(|row| row.get(1).and_then(parse_answers) == Some(3)),
        "release positive answer"
    );
    let entries = release
        .get("counterexamples")
        .and_then(Value::as_array)
        .ok_or("missing release counterexamples")?;
    let mut clauses: Vec<usize> = Vec::new();
    let mut used = 0usize;
    let mut reached = false;
    for mask in sorted_masks() {
        if !clauses.iter().all(|&clause| mask & clause != 0) {
            continue;
        }
        if mask == exp.mask {
            reached = true;
            break;
        }
        if !has_witness(&exp.worlds_data, mask) {
            return Err(format!("unreported sufficient mask {mask}"));
        }
        let entry = entries.get(used).ok_or("missing release counterexample")?;
        ck!(
            entry.get("mask").and_then(Value::as_u64) == Some(mask as u64),
            "counterexample {used} mask"
        );
        let left = parse_world(entry.get("left").ok_or("missing left world")?)?;
        let right = parse_world(entry.get("right").ok_or("missing right world")?)?;
        ck!(
            left.valid() && right.valid(),
            "counterexample {used} invalid world"
        );
        ck!(
            entry.get("left_result").and_then(parse_answers)
                == Some(encode_answers(left.answers()))
                && entry.get("right_result").and_then(parse_answers)
                    == Some(encode_answers(right.answers())),
            "counterexample {used} reported answers"
        );
        ck!(
            left.answers() != right.answers(),
            "counterexample {used} does not separate"
        );
        let hit = entry
            .get("must_hit")
            .and_then(Value::as_u64)
            .and_then(|value| usize::try_from(value).ok())
            .ok_or("missing counterexample must_hit")?;
        let difference = left.signature() ^ right.signature();
        ck!(
            difference & mask == 0,
            "counterexample {used} distinguishes under mask"
        );
        ck!(
            hit == difference && hit != 0 && hit & mask == 0,
            "counterexample {used} must_hit"
        );
        clauses.push(hit);
        used += 1;
    }
    ck!(reached, "release mask not reached by refutation");
    ck!(
        used == entries.len(),
        "release counterexamples not fully consumed"
    );
    Ok(checks)
}

pub(crate) fn validate(synthesis: &Value, exp: &Expected) -> Result<usize, String> {
    let mut checks = 0usize;
    macro_rules! ck {
        ($cond:expr, $($msg:tt)*) => {{
            checks += 1;
            if !($cond) { return Err(format!($($msg)*)); }
        }};
    }
    let programs = synthesis
        .get("programs")
        .and_then(Value::as_array)
        .ok_or("missing synthesis programs")?;
    ck!(
        programs.len() == exp.programs.len(),
        "synthesis program count"
    );
    for (index, actual) in programs.iter().enumerate() {
        let want = exp.programs.get(index).ok_or("missing expected program")?;
        ck!(actual == want, "synthesis program {index}");
    }
    ck!(
        synthesis.get("safe").and_then(Value::as_u64) == Some(exp.safe as u64),
        "synthesis safe count"
    );
    ck!(
        synthesis.get("cut_order") == Some(&json!(CUT_ORDER)),
        "synthesis cut_order"
    );
    let limits = synthesis
        .get("limits")
        .and_then(Value::as_array)
        .ok_or("missing synthesis limits")?;
    ck!(
        limits.len() == LIMITS.len()
            && limits
                .iter()
                .zip(LIMITS)
                .all(|(value, text)| value.as_str() == Some(text)),
        "synthesis limits"
    );
    let release = synthesis.get("release").ok_or("missing release")?;
    checks += validate_release(release, exp)?;
    Ok(checks)
}
