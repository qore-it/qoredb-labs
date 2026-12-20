use serde_json::{Value, json};

const PAIRS: [u8; 3] = [3, 5, 6];
#[derive(Clone, Copy, PartialEq, Eq)]
enum Root {
    Replay,
    Private,
    Native,
}
impl Root {
    fn name(self) -> &'static str {
        match self {
            Self::Replay => "replay",
            Self::Private => "private",
            Self::Native => "native",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    Drain,
    Fold,
    Late,
    Forget,
}
impl Proof {
    fn name(self) -> &'static str {
        match self {
            Self::Drain => "drain",
            Self::Fold => "fold",
            Self::Late => "late",
            Self::Forget => "forget",
        }
    }
}

#[derive(Clone, Copy)]
struct State {
    ballot: u8,
    addressable: u8,
    selected: u8,
    debt: u8,
}

fn position_mask(count: u8) -> u32 {
    if count == 0 { 0 } else { (1u32 << count) - 1 }
}

fn declarative_state(
    root: Root,
    proof: Proof,
    terminal: bool,
    order: [usize; 2],
    tip: u8,
    cut: usize,
    member: usize,
) -> State {
    let Some(rank) = order.iter().position(|&voter| voter == member) else {
        return State {
            ballot: 0,
            addressable: 0,
            selected: 0,
            debt: 0,
        };
    };
    let completed_before = tip / 8 - 1;
    let voted_now = cut > rank;
    let ballot = 8 * (completed_before + u8::from(voted_now));
    let predecessor = tip - 8;
    let predecessor_predecessor = predecessor.saturating_sub(8);
    let installs_at_cut6 = proof == Proof::Drain || (tip == 24 && terminal);
    let sealed_now = installs_at_cut6 && cut == 6;
    let selected = if sealed_now {
        ballot
    } else {
        match proof {
            Proof::Drain => {
                if completed_before > 0 {
                    predecessor
                } else {
                    0
                }
            }
            Proof::Fold => {
                if voted_now {
                    predecessor
                } else {
                    predecessor_predecessor
                }
            }
            Proof::Late => {
                if cut >= 3 {
                    predecessor
                } else {
                    predecessor_predecessor
                }
            }
            Proof::Forget => 0,
        }
    };
    let addressable = if sealed_now {
        ballot
    } else if root == Root::Replay {
        if proof == Proof::Drain && completed_before > 0 {
            predecessor
        } else {
            0
        }
    } else if voted_now {
        tip
    } else {
        predecessor
    };
    let accepted = position_mask(ballot);
    let unresolved = accepted & !position_mask(addressable);
    let replayed = accepted & !position_mask(selected);
    let debt = (unresolved | replayed).count_ones() as u8;
    State {
        ballot,
        addressable,
        selected,
        debt,
    }
}

fn schedule(root: Root, proof: Proof, terminal: bool) -> Result<Value, String> {
    let mut cuts = 0usize;
    let mut peak = 0u8;
    let mut repairable = 0usize;
    let mut fenced = 0usize;
    let mut first: Option<Value> = None;
    for pair in PAIRS {
        let ids: Vec<usize> = (0..3).filter(|i| pair & (1 << i) != 0).collect();
        for order in [[ids[0], ids[1]], [ids[1], ids[0]]] {
            for tip in [8u8, 16, 24] {
                for cut in 0..=6usize {
                    for survivors in PAIRS {
                        cuts += 1;
                        for member in 0..3 {
                            if survivors & (1 << member) == 0 {
                                continue;
                            }
                            let state =
                                declarative_state(root, proof, terminal, order, tip, cut, member);
                            let debt = state.debt;
                            peak = peak.max(debt);
                            let open_end = tip == 24 && cut == 6 && debt != 0;
                            if (debt > 8 || open_end) && first.is_none() {
                                first = Some(json!({
                                    "pair": pair,
                                    "first_voter": order[0],
                                    "tip": tip,
                                    "cut": cut,
                                    "survivors": survivors,
                                    "member": member,
                                    "ballot": state.ballot,
                                    "selected": state.selected,
                                    "addressable": state.addressable,
                                    "debt": debt,
                                    "reason": if debt > 8 { "combined_tail" } else { "terminal" },
                                }));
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
        proof == Proof::Drain || (root != Root::Replay && proof == Proof::Fold && terminal);
    if safe != expected || cuts != 378 || repairable != 12 || fenced != 24 {
        return Err("crash schedule and prefix bound disagree".into());
    }
    Ok(json!({
        "program": {"root": root.name(), "proof": proof.name(), "terminal": terminal},
        "safe": safe,
        "cuts": cuts,
        "peak": peak,
        "first_failure": first,
        "lag_eight": repairable,
        "lag_fenced": fenced,
    }))
}

pub(crate) fn expected_programs() -> Result<Vec<Value>, String> {
    let mut runs = Vec::with_capacity(21);
    for root in [Root::Replay, Root::Private, Root::Native] {
        for proof in [Proof::Drain, Proof::Fold, Proof::Late, Proof::Forget] {
            for terminal in [false, true] {
                if proof == Proof::Drain && !terminal {
                    continue;
                }
                runs.push(schedule(root, proof, terminal)?);
            }
        }
    }
    if runs.len() != 21 {
        return Err("changed recovery program count".into());
    }
    Ok(runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declarative_states_match_known_cut_witnesses() {
        let replay_fold = schedule(Root::Replay, Proof::Fold, true).unwrap();
        assert_eq!(replay_fold["first_failure"]["debt"], 16);
        assert_eq!(replay_fold["first_failure"]["cut"], 1);
        let native_fold = schedule(Root::Native, Proof::Fold, true).unwrap();
        assert_eq!(native_fold["safe"], true);
        assert_eq!(native_fold["peak"], 8);
        let unsafe_fold = schedule(Root::Native, Proof::Fold, false).unwrap();
        assert_eq!(unsafe_fold["first_failure"]["reason"], "terminal");
        let late = schedule(Root::Native, Proof::Late, true).unwrap();
        assert_eq!(late["first_failure"]["debt"], 16);
        for root in [Root::Replay, Root::Private, Root::Native] {
            let drain = schedule(root, Proof::Drain, true).unwrap();
            assert_eq!(drain["safe"], true);
            assert_eq!(drain["first_failure"], Value::Null);
        }
        let native_fold_cut = declarative_state(Root::Native, Proof::Fold, true, [0, 1], 16, 1, 0);
        assert_eq!(
            (
                native_fold_cut.ballot,
                native_fold_cut.selected,
                native_fold_cut.addressable,
                native_fold_cut.debt,
            ),
            (16, 8, 16, 8)
        );
        let replay_late_cut = declarative_state(Root::Replay, Proof::Late, true, [0, 1], 16, 3, 0);
        assert_eq!(
            (
                replay_late_cut.ballot,
                replay_late_cut.selected,
                replay_late_cut.addressable,
                replay_late_cut.debt,
            ),
            (16, 8, 0, 16)
        );
        let absent = declarative_state(Root::Native, Proof::Fold, true, [0, 1], 24, 6, 2);
        assert_eq!(
            (
                absent.ballot,
                absent.selected,
                absent.addressable,
                absent.debt
            ),
            (0, 0, 0, 0)
        );
    }

    #[test]
    fn debt_is_the_explicit_position_union_over_all_cases() {
        for root in [Root::Replay, Root::Private, Root::Native] {
            for proof in [Proof::Drain, Proof::Fold, Proof::Late, Proof::Forget] {
                for terminal in [false, true] {
                    for pair in PAIRS {
                        let ids: Vec<usize> = (0..3).filter(|i| pair & (1 << i) != 0).collect();
                        for order in [[ids[0], ids[1]], [ids[1], ids[0]]] {
                            for tip in [8u8, 16, 24] {
                                for cut in 0..=6usize {
                                    for member in 0..3usize {
                                        let state = declarative_state(
                                            root, proof, terminal, order, tip, cut, member,
                                        );
                                        let accepted = position_mask(state.ballot);
                                        let union = (accepted & !position_mask(state.addressable))
                                            | (accepted & !position_mask(state.selected));
                                        assert_eq!(state.debt as u32, union.count_ones());
                                        assert!(state.debt <= state.ballot);
                                        assert_eq!(state.ballot % 8, 0);
                                        assert_eq!(state.selected % 8, 0);
                                        assert_eq!(state.addressable % 8, 0);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
