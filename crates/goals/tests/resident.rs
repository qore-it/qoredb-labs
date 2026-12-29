//! Interruptions of a three-window history with different responding majorities.
use qoredb_goals::{canonical::sha256_hex, synthesis::resident::*};
use serde::Serialize;
use serde_json::json;

const PLAN: &[u8] = include_bytes!("../../../docs/research/resident-protocol.md");
const SCOPE: Scope = Scope {
    domain: 41,
    generation: 7,
    policy: 5,
};
const PAIRS: [u8; 3] = [3, 5, 6];
const DIRECT: [u8; 3] = [MEMBERS; 3];
const LOCAL: [u8; 3] = [1, 2, 4];

fn members(pair: u8) -> [usize; 2] {
    let a = pair.trailing_zeros();
    [a as usize, (pair ^ (1 << a)).trailing_zeros() as usize]
}

fn view(banks: &[Bank; 3], mask: u8) -> [Bank; 2] {
    members(mask).map(|i| banks[i])
}

fn accepts(bank: &mut Bank, i: usize, accepted: Acceptance, parent: Option<Proof>) {
    bank.slots[i] = Some(Record {
        owner: bank.id,
        accepted,
        parent,
        usable: true,
    });
    *bank.inventory.as_mut().unwrap() |= 1 << i;
}

fn seal(bank: &mut Bank, proof: Proof) {
    bank.terminal = Some(proof);
    *bank.inventory.as_mut().unwrap() |= 1 << WINDOWS;
}

#[derive(Clone, Copy)]
struct Trial {
    banks: [Bank; 3],
    expected: [Acceptance; WINDOWS],
    quorum: [u8; WINDOWS],
    order: [usize; 2],
    parent: Proof,
    late: bool,
}

impl Trial {
    fn start(pairs: [u8; 3], values: u8, mut other: u8, reverse: bool) -> Self {
        let mut banks = std::array::from_fn(|i| Bank {
            id: i as u8,
            inventory: Some(0),
            slots: [None; 3],
            terminal: None,
        });
        let expected = std::array::from_fn(|i| Acceptance {
            scope: SCOPE,
            term: 2 * (i as u64 + 1),
            path: (1 << (i + 1)) | (values >> (2 - i)),
        });
        let mut parent = None;
        for (i, pair) in pairs.iter().copied().enumerate() {
            let value = expected[i];
            if i < 2 {
                for j in members(pair) {
                    accepts(&mut banks[j], i, value, parent);
                }
            }
            let out = (MEMBERS ^ pair).trailing_zeros() as usize;
            match other % 3 {
                1 => accepts(
                    &mut banks[out],
                    i,
                    Acceptance {
                        term: value.term - 1,
                        path: value.path ^ 1,
                        ..value
                    },
                    parent,
                ),
                2 if i < 2 => accepts(&mut banks[out], i, value, parent),
                _ => (),
            }
            if i < 2 {
                parent = Some(Proof {
                    selected: value,
                    votes: pair,
                    applied: pair,
                });
                other /= 3;
            }
        }
        let mut order = members(pairs[2]);
        if reverse {
            order.reverse();
        }
        Self {
            banks,
            expected,
            quorum: pairs,
            order,
            parent: parent.unwrap(),
            late: other == 2,
        }
    }

    // An interrupted, unprotected command makes no durable record. A
    // durable late write is not a response, application, or third signer.
    fn advance(&mut self, step: usize) {
        let pair = self.quorum[2];
        let value = self.expected[2];
        match step {
            0 => (),
            1 | 2 => {
                accepts(
                    &mut self.banks[self.order[step - 1]],
                    2,
                    value,
                    Some(self.parent),
                );
                if step == 2 && self.late {
                    let spare = (MEMBERS ^ pair).trailing_zeros() as usize;
                    accepts(&mut self.banks[spare], 2, value, Some(self.parent));
                }
            }
            3 | 4 => (), // application is lost on restart until proved
            5 | 6 => seal(
                &mut self.banks[self.order[step - 5]],
                Proof {
                    selected: value,
                    votes: pair,
                    applied: pair,
                },
            ),
            _ => unreachable!(),
        }
    }

    fn receipts(&self) -> [Application; 2] {
        self.order.map(|id| Application {
            owner: id as u8,
            after_votes: self.quorum[2],
            decision: self.expected[2],
        })
    }
}

#[derive(Default, Serialize)]
struct Counts {
    observations: u64,
    chosen: u64,
    acknowledged: u64,
    sealed: u64,
    pending: u64,
    rival_adoptions: u64,
    disjoint_chain: u64,
    full_union_max: usize,
    local_over_eight: u64,
    local_union_max: usize,
    broken_route_cases: u64,
    broken_route_unavailable: u64,
    broken_route_over_eight: u64,
    shared_blackout_unavailable: u64,
}

fn check(t: &Trial, step: usize, survivors: u8, ack: bool, c: &mut Counts) {
    let seen = view(&t.banks, survivors);
    let recovered = recover(SCOPE, seen).unwrap();
    c.observations += 1;
    // External oracle: compare all forced selections and their exact
    // surviving custody, including the case with no visible third record.
    let end_visible = step == 6 || step == 5 && survivors & (1 << t.order[0]) != 0;
    let newest_visible = seen.iter().any(|b| b.slots[2].is_some());
    let installed = if end_visible {
        3
    } else if newest_visible {
        2
    } else {
        1
    };
    assert_eq!(recovered.selected.len(), installed);
    for (i, s) in recovered.selected.iter().enumerate() {
        assert_eq!(s.accepted, t.expected[i]);
        assert_eq!(s.holders, t.quorum[i] & survivors);
    }
    if end_visible {
        assert!(recovered.pending.is_none());
        c.sealed += 1;
        if t.quorum.into_iter().fold(MEMBERS, |a, b| a & b) == 0 {
            c.disjoint_chain += 1;
            assert!(
                recovered
                    .selected
                    .iter()
                    .fold(MEMBERS, |a, b| a & b.holders)
                    == 0
            );
        }
    } else {
        let tail = recovered.pending.unwrap();
        assert_eq!(tail, t.banks[tail.owner as usize].slots[installed].unwrap());
        assert_ne!(survivors & (1 << tail.owner), 0);
        if !newest_visible {
            assert_eq!(tail.accepted, t.expected[1]);
        } else if step >= 2 || step == 1 && (1 << t.order[0]) & survivors != 0 {
            assert_eq!(tail.accepted, t.expected[2]);
        } else {
            assert_eq!(tail.accepted.path, t.expected[2].path ^ 1);
            assert_eq!(tail.accepted.term, 5);
            c.rival_adoptions += 1;
        }
        c.pending += 1;
    }
    c.chosen += u64::from(step >= 2);
    c.acknowledged += u64::from(ack);
    let full = recovered.access(DIRECT);
    assert!(full.direct && full.worst_union <= WIDTH);
    c.full_union_max = c.full_union_max.max(full.worst_union);
    let local = recovered.access(LOCAL);
    c.local_union_max = c.local_union_max.max(local.worst_union);
    c.local_over_eight += u64::from(local.worst_union > WIDTH);
    c.shared_blackout_unavailable += u64::from(!recovered.access([0; 3]).direct);
    for reader in members(survivors) {
        let mut routes = DIRECT;
        routes[reader] = 1 << reader;
        let degraded = recovered.access(routes);
        c.broken_route_cases += 1;
        c.broken_route_unavailable += u64::from(!degraded.direct);
        c.broken_route_over_eight += u64::from(degraded.worst_union > WIDTH);
    }
}

#[test]
fn rotate_every_window_and_erase_all_volatile_state() {
    let mut counts = Counts::default();
    for choices in 0..27 {
        let pairs = [choices % 3, choices / 3 % 3, choices / 9].map(|p| PAIRS[p]);
        for values in 0..8 {
            for other in 0..27 {
                for reverse in [false, true] {
                    let mut t = Trial::start(pairs, values, other, reverse);
                    for step in 0..7 {
                        t.advance(step);
                        let responses = view(&t.banks, pairs[2]);
                        let applications = t.receipts();
                        let received = step.saturating_sub(2).min(2);
                        let ack =
                            releasable(t.expected[2], responses, &applications[..received], DIRECT)
                                .unwrap();
                        assert_eq!(ack, step >= 4);
                        for survivors in PAIRS {
                            check(&t, step, survivors, ack, &mut counts);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(counts.observations, 27 * 8 * 27 * 2 * 7 * 3);
    assert_eq!(counts.observations, counts.sealed + counts.pending);
    assert_eq!(counts.acknowledged, 27 * 8 * 27 * 2 * 3 * 3);
    assert_eq!(counts.shared_blackout_unavailable, counts.observations);
    assert_eq!(counts.broken_route_cases, 2 * counts.observations);
    assert!(counts.local_over_eight > 0 && counts.disjoint_chain > 0 && counts.rival_adoptions > 0);
    assert!(counts.broken_route_over_eight > 0);
    assert_eq!((counts.full_union_max, counts.local_union_max), (8, 24));
    println!(
        "\nQOREDB_RESIDENT_CUTS {}",
        json!({
            "schema":"qoredb-goals/resident-recovery/v1","counts":counts,
            "protocol_sha256":sha256_hex(PLAN),"synthetic":true,
            "qualification_evidence":false,"promotion":false,"deployment_authorized":false
        })
    );
}

#[test]
fn two_local_successes_do_not_prove_matching_application() {
    let mut t = Trial::start([3, 6, 5], 5, 0, false);
    for step in 0..=4 {
        t.advance(step);
    }
    let votes = view(&t.banks, 5);
    let value = t.expected[2];
    let [a, b] = t.receipts();
    assert!(releasable(value, votes, &[a, b], DIRECT).unwrap());
    assert!(!releasable(value, votes, &[a, b], LOCAL).unwrap());
    assert!(!releasable(value, votes, &[], DIRECT).unwrap());
    for other in [
        a,
        Application { owner: 1, ..b },
        Application {
            after_votes: 3,
            ..b
        },
        Application {
            decision: Acceptance { term: 5, ..value },
            ..b
        },
        Application {
            decision: Acceptance {
                path: value.path ^ 1,
                ..value
            },
            ..b
        },
    ] {
        assert!(!releasable(value, votes, &[a, other], DIRECT).unwrap());
    }
    let mut lost = votes;
    lost[0].slots[2].as_mut().unwrap().usable = false;
    assert!(!releasable(value, lost, &[a, b], DIRECT).unwrap());
}

fn closed() -> [Bank; 3] {
    let mut t = Trial::start([3, 6, 5], 5, 0, false);
    for step in 0..7 {
        t.advance(step);
    }
    t.banks
}

#[test]
fn no_single_bank_needs_all_the_records_but_a_header_is_not_a_mount() {
    let banks = closed();
    assert!(banks.iter().all(|b| b.slots.iter().flatten().count() == 2));
    for pair in PAIRS {
        let seen = view(&banks, pair);
        let recovery = recover(SCOPE, seen).unwrap();
        assert_eq!(recovery.selected.len(), 3);
        assert!(recovery.access(DIRECT).direct);
        assert_eq!(recovery.access(LOCAL).missing, members_mask(pair, 8));
        let mut blind = seen;
        for bank in &mut blind {
            for r in bank.slots.iter_mut().flatten() {
                r.usable = false;
            }
        }
        assert!(recover(SCOPE, blind).is_err());
    }
}

#[test]
fn losing_a_holder_after_selection_is_not_a_permanent_lease() {
    // AB, BC, AC; after losing B, A is the only source of the first
    // window, C the only source of the second. A cached proof is not data.
    let mut observed = view(&closed(), 5);
    let plan = recover(SCOPE, observed).unwrap();
    assert!(plan.access(DIRECT).direct);
    for lost in [1, 4] {
        let access = plan.access([MEMBERS ^ lost; 3]);
        assert!(!access.direct);
        assert_eq!(access.missing, [8, 0, 8]);
        let mut damaged = observed;
        for bank in &mut damaged {
            if 1 << bank.id == lost {
                for r in bank.slots.iter_mut().flatten() {
                    r.usable = false;
                }
            }
        }
        assert!(recover(SCOPE, damaged).is_err());
    }
    // Losing just one of two available copies of the same selected
    // window still leaves an exact source.
    observed[0].slots[2].as_mut().unwrap().usable = false;
    let remaining = recover(SCOPE, observed).unwrap();
    assert_eq!(remaining.selected[2].holders, 4);
    assert!(remaining.access(DIRECT).direct);
}

#[test]
fn interrupted_adoption_must_carry_its_original_predecessor() {
    for p in PAIRS {
        let mut t = Trial::start([3, 6, p], 3, 9, false);
        for step in 0..=4 {
            t.advance(step);
        }
        for elected in PAIRS {
            let pending = recover(SCOPE, view(&t.banks, elected))
                .unwrap()
                .pending
                .unwrap();
            assert_eq!(pending.accepted, t.expected[2]);
            for first in members(elected) {
                let mut banks = t.banks;
                let next = Acceptance {
                    term: 7,
                    ..pending.accepted
                };
                accepts(&mut banks[first], 2, next, pending.parent);
                for survivors in PAIRS {
                    let seen = view(&banks, survivors);
                    let plan = recover(SCOPE, seen).unwrap();
                    assert_eq!(plan.pending.unwrap().accepted.path, t.expected[2].path);
                    assert_eq!(plan.access(DIRECT).worst_union, WIDTH);
                    assert!(!releasable(next, seen, &[], DIRECT).unwrap());
                }
                banks[first].slots[2].as_mut().unwrap().parent = None;
                assert!(recover(SCOPE, view(&banks, elected)).is_err());
            }
        }
    }
}

fn members_mask(pair: u8, n: usize) -> [usize; 3] {
    std::array::from_fn(|i| if pair & (1 << i) != 0 { n } else { 0 })
}

#[test]
fn inconsistent_evidence_is_never_fresh_authority() {
    let good = view(&closed(), 5);
    assert!(recover(SCOPE, good).is_ok());
    assert!(recover(SCOPE, [good[0], good[0]]).is_err());
    assert!(recover(Scope { policy: 6, ..SCOPE }, good).is_err());
    let veto = |damage: fn(&mut [Bank; 2])| {
        let mut b = good;
        damage(&mut b);
        assert!(recover(SCOPE, b).is_err(), "{b:?}");
    };
    veto(|b| b[0].inventory = None);
    veto(|b| b[0].slots[0] = None);
    veto(|b| b[0].slots[0].as_mut().unwrap().usable = false);
    veto(|b| b[0].slots[0].as_mut().unwrap().owner = 2);
    veto(|b| b[0].slots[0].as_mut().unwrap().accepted.scope.generation += 1);
    veto(|b| b[0].slots[0].as_mut().unwrap().accepted.scope.domain += 1);
    veto(|b| b[0].slots[0].as_mut().unwrap().accepted.term += 1);
    veto(|b| b[0].slots[2].as_mut().unwrap().parent = None);
    veto(|b| {
        b[1].slots[1]
            .as_mut()
            .unwrap()
            .parent
            .as_mut()
            .unwrap()
            .selected
            .path ^= 1
    });
    veto(|b| b[0].terminal.as_mut().unwrap().applied = 1);
    veto(|b| b[1].terminal.as_mut().unwrap().votes = 1);
    veto(|b| {
        b[0].terminal = None;
        b[0].inventory = Some(5);
        b[0].slots[2].as_mut().unwrap().accepted.path ^= 1;
    });
    veto(|b| {
        b[1].slots[1] = None;
        b[1].inventory = Some(12);
    });
}

#[test]
fn no_fixed_remote_neighbour_suffices_for_every_majority() {
    // Enumerate all direct access sets, including the reader itself.
    // Any surviving group has f+1 members. The previous write may have
    // reached any f+1, not a geographically convenient one.
    for f in 1..=4 {
        let n = 2 * f + 1;
        let all = (1u16 << n) - 1;
        let quorums: Vec<_> = (1..=all).filter(|m| m.count_ones() == f + 1).collect();
        for reach in (1..=all).filter(|m| m & 1 != 0) {
            let safe = quorums
                .iter()
                .filter(|s| **s & 1 != 0)
                .all(|s| quorums.iter().all(|w| w & s & reach != 0));
            assert_eq!(safe, reach == all);
        }
    }
}
