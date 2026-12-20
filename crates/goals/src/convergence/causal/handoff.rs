//! Two proposals on a rotating pair. Member masks are in the same configuration.
use super::*;
use serde::Serialize;
use std::collections::BTreeMap;

const PAIRS: [u8; 3] = [3, 5, 6];
const CUTS: [&str; 9] = [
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
const CHOICES: [(&str, usize); 4] = [("before", 1), ("between", 3), ("after", 5), ("omit", 9)];

#[derive(Clone, Copy, Default, Serialize)]
struct Disk {
    parent: u8,
    term: u8,
    value: u8,
    closed: bool,
}

#[derive(Clone, Copy, Serialize)]
struct Case {
    old: u8,
    new: u8,
    first: u8,
    parent: u8,
    candidate: u8,
    rival: bool,
}

#[derive(Clone, Copy, Serialize)]
struct Snapshot {
    case: Case,
    cut: usize,
    survivors: u8,
    disk: [Disk; 3],
    recovery: u8,
    debt: [u8; 3],
}

fn member(bit: u8) -> usize {
    bit.trailing_zeros() as usize
}

impl Snapshot {
    fn observation(self, fields: u8) -> [u8; 10] {
        let mut key = [0; 10];
        key[0] = self.survivors;
        for (i, d) in self.disk.iter().enumerate() {
            if self.survivors & (1 << i) == 0 {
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
    fn required(self) -> (u8, u8) {
        (self.case.parent, self.case.candidate)
    }
}

fn snapshot(case: Case, cut: usize, survivors: u8, disk: [Disk; 3]) -> Result<Snapshot> {
    let visible = |i: usize| survivors & (1 << i) != 0;
    let mut recovery = 0;
    let mut term = 0;
    for (i, d) in disk.iter().enumerate().filter(|(i, _)| visible(*i)) {
        if d.term == term {
            check(d.value == recovery, "split acceptance in one term")?;
        }
        if d.term > term {
            term = d.term;
            recovery = d.value;
        }
        check(
            d.parent == 0 || d.parent == case.parent,
            "wrong installed prefix",
        )?;
        check(
            !d.closed || d.value == case.candidate && (case.new & (1 << i)) != 0,
            "unselected seal",
        )?;
    }
    if cut >= 4 {
        check(recovery == case.candidate, "recovery lost a chosen value")?;
    }
    let debt = std::array::from_fn(|i| {
        if !visible(i) {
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
    Ok(Snapshot {
        case,
        cut,
        survivors,
        disk,
        recovery,
        debt,
    })
}

fn sequence(case: Case, install: usize) -> Result<Vec<Snapshot>> {
    let mut disk = [Disk::default(); 3];
    for (i, d) in disk.iter_mut().enumerate() {
        if case.old & (1 << i) != 0 {
            d.parent = case.parent;
        }
    }
    let leaving = member(case.old & !case.new);
    let joining = member(case.new & !case.old);
    if case.rival {
        disk[leaving].term = 2;
        disk[leaving].value = 3 - case.candidate;
    }
    let mut all = vec![];
    for cut in 0..CUTS.len() {
        if cut == install {
            disk[joining].parent = case.parent;
        }
        if cut == 2 || cut == 4 {
            let id = member(if cut == 2 {
                case.first
            } else {
                case.first ^ case.new
            });
            disk[id].value = case.candidate;
            disk[id].term = 3;
        }
        if cut == 8 {
            for (i, d) in disk.iter_mut().enumerate() {
                d.closed = case.new & (1 << i) != 0;
            }
        }
        for survivors in PAIRS {
            all.push(snapshot(case, cut, survivors, disk)?);
        }
    }
    Ok(all)
}

fn cases() -> Vec<Case> {
    let mut cases = vec![];
    for old in PAIRS {
        for new in PAIRS.into_iter().filter(|p| *p != old) {
            for first in [old & new, new & !old] {
                for parent in [1, 2] {
                    for candidate in [1, 2] {
                        for rival in [false, true] {
                            cases.push(Case {
                                old,
                                new,
                                first,
                                parent,
                                candidate,
                                rival,
                            });
                        }
                    }
                }
            }
        }
    }
    cases
}

fn distinguish(rows: &[Snapshot], fields: u8) -> Value {
    let mut seen = BTreeMap::new();
    let mut first = None;
    let mut ambiguous = 0;
    for &s in rows {
        let key = s.observation(fields);
        let prior = *seen.entry(key).or_insert(s);
        if prior.required() != s.required() {
            ambiguous += 1;
            if first.is_none() {
                first = Some(json!({"observation":key,"left":prior,"right":s}));
            }
        }
    }
    json!({"fields":fields,"classes":seen.len(),"incompatible":ambiguous,"first":first})
}

pub(super) fn solve() -> Result<Value> {
    let menu = cases();
    let mut schedules = vec![];
    let mut required = vec![];
    for (name, at) in CHOICES {
        let mut fenced = [0; 9];
        let mut peak = 0;
        let mut first = None;
        let mut unready = 0;
        let mut matched = 0;
        let mut recovered = 0;
        let mut after = 0;
        for &case in &menu {
            for s in sequence(case, at)? {
                let missing = s.disk.iter().any(|d| d.term == 3 && d.parent == 0);
                let cost = *s.debt.iter().max().expect("three members");
                if cost > 8 {
                    fenced[s.cut] += 1;
                }
                if missing {
                    unready += 1;
                }
                if s.cut >= 2 {
                    peak = peak.max(cost);
                    if missing || cost > 8 {
                        after += 1;
                        if first.is_none() {
                            first = Some(s);
                        }
                    }
                }
                if cost <= 8 && !missing {
                    recovered += 1;
                    if s.cut >= 4 {
                        matched += 1;
                        if at == 1 {
                            required.push(s);
                        }
                    }
                }
            }
        }
        let total = menu.len() * CUTS.len() * PAIRS.len();
        schedules.push(json!({"handoff":name,"total":total,"recovered":recovered,
            "unavailable":total-recovered,"fenced_by_cut":fenced,"unready":unready,
            "post_vote_peak":peak,"post_vote_failures":after,"matched_majorities":matched,
            "safe":first.is_none(),"first_failure":first}));
    }
    let observations = (0..8)
        .map(|m| distinguish(&required, m))
        .collect::<Vec<_>>();
    let admitted = schedules[0]["safe"] == true
        && !required.is_empty()
        && observations[7]["incompatible"] == 0;
    Ok(
        json!({"cases":menu.len(),"cuts":CUTS,"schedules":schedules,"forced":required.len(),
        "field_bits":["parent","term","value"],"projections":observations,"admitted":admitted,
        "limits":["One fixed configuration, a known decided parent and at most one old unchosen rival.",
            "Fenced survivor pairs are unavailable. A highest visible vote is an adoption obligation, not an ACK."]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rival_cannot_override_new_term_and_lag_is_not_free() {
        let report = solve().unwrap();
        assert_eq!(report["cases"], 96);
        assert_eq!(report["admitted"], true);
        let plans = report["schedules"].as_array().unwrap();
        assert_eq!(plans[0]["fenced_by_cut"][0], 48);
        assert_eq!(plans[0]["matched_majorities"], 1440);
        assert!(
            plans[1..]
                .iter()
                .all(|v| v["safe"] == false && v["post_vote_peak"] == 16)
        );
        for p in &report["projections"].as_array().unwrap()[..7] {
            assert!(p["incompatible"].as_u64().unwrap() > 0);
            assert_ne!(p["first"]["left"]["case"], p["first"]["right"]["case"]);
        }
    }

    #[test]
    fn rival_observation_charges_fetch_and_adoption_once() {
        let case = Case {
            old: 3,
            new: 6,
            first: 2,
            parent: 1,
            candidate: 2,
            rival: true,
        };
        let mut rows = sequence(case, 1)
            .unwrap()
            .into_iter()
            .filter(|s| s.survivors == 5);
        let entry = rows.next().unwrap();
        assert_eq!((entry.recovery, entry.debt), (1, [8, 0, 16]));
        let copied = rows.next().unwrap();
        assert_eq!((copied.recovery, copied.debt), (1, [8, 0, 8]));
        let chosen = rows.nth(2).unwrap();
        assert_eq!((chosen.recovery, chosen.debt), (2, [8, 0, 8]));
        let final_state = rows.next_back().unwrap();
        assert_eq!(final_state.debt, [8, 0, 0]);
    }
}
