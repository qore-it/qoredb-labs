//! Counterexample-guided selection of sufficient observations, then crash cuts.
use super::*;

const PAIRS: [u8; 3] = [3, 5, 6];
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

#[derive(Clone, Copy, Serialize)]
struct World {
    votes: u8,
    other: u8,
    applied: u8,
    replies: u8,
    checks: u8,
}

impl World {
    fn signature(self) -> usize {
        let flags = [
            (self.votes | self.other).count_ones() >= 2,
            self.votes.count_ones() >= 2,
            self.applied.count_ones() >= 2,
            (self.applied & self.votes).count_ones() >= 2,
            self.replies.count_ones() >= 2,
        ];
        flags
            .into_iter()
            .enumerate()
            .fold(usize::from(self.checks) << 5, |k, (i, set)| {
                k | (usize::from(set) << i)
            })
    }

    fn answers(self) -> [bool; 2] {
        let contains_pair = |m: u8| PAIRS.iter().any(|&p| m & p == p);
        let ack = contains_pair(self.votes) && contains_pair(self.applied & self.votes);
        [ack, ack && contains_pair(self.replies) && self.checks == 31]
    }
}

fn worlds() -> Vec<World> {
    let mut all = vec![];
    for votes in 0u8..8 {
        for other in 0u8..8 {
            if votes & other != 0 {
                continue;
            }
            for applied in 0u8..8 {
                // An application message may describe a competing value.
                if applied & !(votes | other) != 0 {
                    continue;
                }
                for replies in 0..8 {
                    for checks in 0..32 {
                        all.push(World {
                            votes,
                            other,
                            applied,
                            replies,
                            checks,
                        });
                    }
                }
            }
        }
    }
    all
}

fn witness(all: &[World], mask: usize) -> Option<(World, World)> {
    let mut seen = [None::<World>; 1 << FEATURES.len()];
    for &row in all {
        let first = *seen[row.signature() & mask].get_or_insert(row);
        if first.answers() != row.answers() {
            return Some((first, row));
        }
    }
    None
}

fn guards() -> Result<Value> {
    let all = worlds();
    let mut clauses = Vec::new();
    let mut rejected = vec![];
    let mut menu: Vec<_> = (0usize..1 << FEATURES.len()).collect();
    menu.sort_by_key(|m| (m.count_ones(), *m));
    for candidate in menu {
        if !clauses.iter().all(|&c| candidate & c != 0) {
            continue;
        }
        if let Some((a, b)) = witness(&all, candidate) {
            let different = a.signature() ^ b.signature();
            check(
                different != 0 && different & candidate == 0,
                "no observable distinction",
            )?;
            clauses.push(different);
            rejected.push(
                json!({"mask":candidate,"left":a,"right":b,"left_result":a.answers(),
                "right_result":b.answers(),"must_hit":different}),
            );
        } else {
            let mut table = std::collections::BTreeMap::new();
            for &w in &all {
                table.insert(w.signature() & candidate, w.answers());
            }
            let names = FEATURES
                .iter()
                .enumerate()
                .filter_map(|(i, n)| (candidate & (1 << i) != 0).then_some(n))
                .collect::<Vec<_>>();
            let rows = table.into_iter().collect::<Vec<_>>();
            return Ok(
                json!({"worlds":all.len(),"features":FEATURES,"mask":candidate,
                "kept":names,"counterexamples":rejected,"table":rows}),
            );
        }
    }
    Err(invalid("no sufficient native observation set"))
}

#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Root {
    Replay,
    Private,
    Native,
}
#[derive(Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Proof {
    Drain,
    Fold,
    Late,
    Forget,
}
#[derive(Clone, Copy, Serialize)]
struct Program {
    root: Root,
    proof: Proof,
    terminal: bool,
}

#[derive(Clone, Copy, Default)]
struct Durable {
    ballot: u8,
    addressable: u8,
    selected: u8,
}

impl Durable {
    fn install(&mut self) {
        self.selected = self.ballot;
        self.addressable = self.ballot;
    }

    fn vote(&mut self, p: Program, tip: u8) {
        if p.proof == Proof::Fold {
            self.selected = self.ballot;
        }
        if p.root != Root::Replay {
            self.addressable = tip;
        }
        self.ballot = tip;
    }

    fn debt(self) -> u8 {
        self.ballot - self.addressable.min(self.selected)
    }
}

fn schedule(p: Program) -> Result<Value> {
    let mut cuts = 0;
    let mut peak = 0;
    let mut fenced = 0;
    let mut repairable = 0;
    let mut first = None;
    for pair in PAIRS {
        let ids = (0..3).filter(|i| pair & (1 << i) != 0).collect::<Vec<_>>();
        for order in [[ids[0], ids[1]], [ids[1], ids[0]]] {
            let mut disk = [Durable::default(); 3];
            for tip in [8u8, 16, 24] {
                for cut in 0..=6 {
                    match cut {
                        1 | 2 => disk[order[cut - 1]].vote(p, tip),
                        3 if p.proof == Proof::Late => {
                            for i in order {
                                disk[i].selected = tip - 8;
                            }
                        }
                        6 if p.proof == Proof::Drain || (tip == 24 && p.terminal) => {
                            for i in order {
                                disk[i].install();
                            }
                        }
                        _ => {}
                    }
                    for survivors in PAIRS {
                        cuts += 1;
                        for (i, d) in disk.iter().enumerate() {
                            if survivors & (1 << i) == 0 {
                                continue;
                            }
                            let debt = d.debt();
                            peak = peak.max(debt);
                            let open_end = tip == 24 && cut == 6 && debt != 0;
                            if (debt > 8 || open_end) && first.is_none() {
                                first = Some(
                                    json!({"pair":pair,"first_voter":order[0],"tip":tip,"cut":cut,
                                    "survivors":survivors,"member":i,"ballot":d.ballot,
                                    "selected":d.selected,"addressable":d.addressable,
                                    "debt":debt,"reason":if debt>8{"combined_tail"}else{"terminal"}}),
                                );
                            }
                        }
                        if cut == 6 && survivors != pair {
                            if tip == 8 {
                                repairable += 1;
                            } else {
                                fenced += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    let safe = first.is_none();
    let expected =
        p.proof == Proof::Drain || (p.root != Root::Replay && p.proof == Proof::Fold && p.terminal);
    check(
        safe == expected && cuts == 378 && repairable == 12 && fenced == 24,
        "crash schedule and prefix bound disagree",
    )?;
    Ok(
        json!({"program":p,"safe":safe,"cuts":cuts,"peak":peak,"first_failure":first,
        "lag_eight":repairable,"lag_fenced":fenced}),
    )
}

pub(super) fn synthesize() -> Result<Value> {
    let mut runs = vec![];
    for root in [Root::Replay, Root::Private, Root::Native] {
        for proof in [Proof::Drain, Proof::Fold, Proof::Late, Proof::Forget] {
            for terminal in [false, true] {
                if proof == Proof::Drain && !terminal {
                    continue;
                }
                runs.push(schedule(Program {
                    root,
                    proof,
                    terminal,
                })?);
            }
        }
    }
    let safe = runs.iter().filter(|r| r["safe"] == true).count();
    check(safe == 5, "unexpected proof frontier")?;
    Ok(json!({"release":guards()?,"programs":runs,"safe":safe,
        "cut_order":["before","one_vote","pair_vote","late_proof","one_application","pair_application","drain_or_continue"],
        "limits":["Issue on one fixed pair per trace. A member 16 or 24 positions behind is fenced, not repaired.",
        "Cuts assume atomic recovery of the old or new frame. Durability, fencing and liveness are not proved by enumeration."]}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_cheaper_release_mask_or_vacuous_refusal() {
        let result = guards().unwrap();
        let winner = result["mask"].as_u64().unwrap() as usize;
        let rows = worlds();
        assert_eq!(rows.len(), 125 * 8 * 32);
        assert_eq!(winner, 0b1111111000);
        for key in 0usize..1024 {
            if key.count_ones() < winner.count_ones() {
                assert!(witness(&rows, key).is_some());
            }
        }
        assert!(witness(&rows, winner).is_none());
        assert!(
            result["table"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row[1] == json!([true, true]))
        );
    }
    #[test]
    fn interrupted_second_vote_must_not_double_the_suffix() {
        let mut p = Program {
            root: Root::Replay,
            proof: Proof::Fold,
            terminal: true,
        };
        let r = schedule(p).unwrap();
        assert_eq!(r["first_failure"]["debt"], 16);
        assert_eq!(r["first_failure"]["cut"], 1);
        p.root = Root::Native;
        assert_eq!(schedule(p).unwrap()["peak"], 8);
        p.terminal = false;
        assert_eq!(schedule(p).unwrap()["first_failure"]["reason"], "terminal");
        p.proof = Proof::Late;
        assert_eq!(schedule(p).unwrap()["first_failure"]["debt"], 16);
    }
}
