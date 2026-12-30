//! Recovery gets fenced inventories and the required placement generation,
//! not the scheduler's state. Symbols represent verified, immutable records.
use qoredb_goals::{canonical::sha256_hex, synthesis::resident::WIDTH};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};

const PLAN: &[u8] = include_bytes!("../../../docs/research/triad-protocol.md");
const PAIRS: [u8; 3] = [3, 6, 5];
const PUBLISHERS: u8 = 6;
const ZONES: u8 = 15;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Manifest {
    generation: u8,
    zones: [[u8; 32]; 4],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Seal {
    selected: Manifest,
    votes: u8,
    applied: u8,
}

#[derive(Clone, Copy, Default)]
struct Home {
    hot: Option<[u8; WIDTH]>,
    vote: Option<Manifest>,
    seal: Option<Seal>,
    indexed: bool,
}

#[derive(Clone, Copy)]
struct Zone {
    role: u8,
    checked: bool,
    // Three triangles for eight one-byte symbols and one pad.
    packets: [[u8; 2]; 3],
}

fn encode(input: [u8; WIDTH], role: usize) -> [[u8; 2]; 3] {
    std::array::from_fn(|parity| {
        let triple: [u8; 3] =
            std::array::from_fn(|i| input.get(3 * parity + i).copied().unwrap_or(0));
        if role == parity {
            return [triple[0] ^ triple[1] ^ triple[2], 0];
        }
        let omit = role - usize::from(role > parity);
        std::array::from_fn(|i| triple[i + usize::from(i >= omit)])
    })
}

fn stamp(z: &Zone) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update([z.role]);
    for row in z.packets {
        h.update(row);
    }
    h.finalize().into()
}

fn recover(zones: &[Zone; 4], mask: u8, position: usize) -> Option<u8> {
    let (p, i) = (position / 3, position % 3);
    for (z, zone) in zones.iter().enumerate() {
        if mask & (1 << z) == 0 || z == p {
            continue;
        }
        let omit = z - usize::from(z > p);
        if i != omit {
            return Some(zone.packets[p][i - usize::from(i > omit)]);
        }
    }
    let peer = i + usize::from(i >= p);
    let need = (1 << peer) | (1 << p);
    if mask & need != need {
        return None;
    }
    let [a, b] = zones[peer].packets[p];
    Some(zones[p].packets[p][0] ^ a ^ b)
}

#[derive(Clone)]
struct Sites {
    homes: [Home; 3],
    cold: [Zone; 4],
}

#[derive(Debug, Eq, PartialEq)]
enum Answer {
    Hot(u8),
    Retained(u8),
    Pending,
    Gap,
    Denied,
}

fn valid(seal: Seal) -> bool {
    seal.selected.generation == 2 && seal.votes == seal.applied && seal.votes == PUBLISHERS
}

fn read(s: &Sites, homes: u8, zones: u8, position: usize, authorized: bool) -> Answer {
    if !authorized {
        return Answer::Denied;
    }
    if position >= WIDTH || !PAIRS.contains(&homes) {
        return Answer::Gap;
    }
    let mut proof = None;
    let mut pending = false;
    let mut inline = None;
    for (i, h) in s
        .homes
        .iter()
        .enumerate()
        .filter(|(i, _)| homes & (1 << i) != 0)
    {
        if !h.indexed {
            return Answer::Gap;
        }
        if let Some(seal) = h.seal {
            if !valid(seal)
                || seal.votes & (1 << i) == 0
                || h.vote != Some(seal.selected)
                || proof.is_some_and(|old| old != seal)
            {
                return Answer::Gap;
            }
            proof = Some(seal);
        }
        pending |= h.vote.is_some();
        if let Some(rows) = h.hot {
            if inline.is_some_and(|prior| prior != rows) {
                return Answer::Gap;
            }
            inline = Some(rows);
        }
    }
    if let Some(seal) = proof {
        if zones.count_ones() < 2 || zones & !ZONES != 0 {
            return Answer::Gap;
        }
        for (z, role) in s.cold.iter().enumerate() {
            if zones & (1 << z) != 0
                && (!role.checked
                    || role.role as usize != z
                    || stamp(role) != seal.selected.zones[z])
            {
                return Answer::Gap;
            }
        }
        return recover(&s.cold, zones, position).map_or(Answer::Gap, Answer::Retained);
    }
    if pending {
        return Answer::Pending;
    }
    inline.map_or(Answer::Gap, |rows| Answer::Hot(rows[position]))
}

fn base(verified: u8) -> Sites {
    let labels = std::array::from_fn(|i| 10 + i as u8);
    Sites {
        homes: std::array::from_fn(|i| Home {
            hot: (i < 2).then_some(labels),
            indexed: true,
            ..Default::default()
        }),
        cold: std::array::from_fn(|i| Zone {
            role: i as u8,
            checked: verified & (1 << i) != 0,
            packets: encode(labels, i),
        }),
    }
}

fn admission(s: &Sites) -> Option<Manifest> {
    let original = s.homes[0].hot?;
    if s.homes[1].hot != Some(original)
        || s.homes[0].vote.is_some()
        || s.homes[0].seal.is_some()
        || s.homes.iter().any(|h| !h.indexed)
    {
        return None;
    }
    for (i, z) in s.cold.iter().enumerate() {
        if !z.checked || usize::from(z.role) != i || z.packets != encode(original, i) {
            return None;
        }
    }
    Some(Manifest {
        generation: 2,
        zones: s.cold.each_ref().map(stamp),
    })
}

// Fixed B+C publication after the A+B base. A live receipt cannot
// survive this simulated crash. Only the installed seal does.
fn advance(world: &mut Sites, choice: Manifest, first: usize, step: usize) {
    let second = 3 - first;
    if step >= 1 {
        world.homes[first].vote = Some(choice);
    }
    if step >= 2 {
        world.homes[second].vote = Some(choice);
    }
    let applied = match step {
        0..=2 => 0,
        3 => 1 << first,
        _ => PUBLISHERS,
    };
    if step >= 5 {
        let proof = Seal {
            selected: choice,
            votes: PUBLISHERS,
            applied,
        };
        assert!(valid(proof));
        world.homes[first].seal = Some(proof);
        if step >= 6 {
            world.homes[second].seal = Some(proof);
        }
    }
}

fn retire(s: &mut Sites, selected: Manifest, readback: u8, withdrawn: bool, live: u8) -> bool {
    if readback != PUBLISHERS || !withdrawn || live != ZONES || admission(s) != Some(selected) {
        return false;
    }
    for home in &s.homes[1..] {
        let Some(proof) = home.seal else { return false };
        if !valid(proof) || proof.selected != selected || home.vote != Some(selected) {
            return false;
        }
    }
    for home in &mut s.homes {
        home.hot = None;
    }
    true
}

#[derive(Default, Serialize)]
struct Counts {
    observations: u64,
    served_hot: u64,
    served_retained: u64,
    pending: u64,
    revoked: u64,
    lost_common: u64,
    shared_blackouts: u64,
    retire_checks: u64,
    eligible: u64,
}

#[test]
fn crash_state_matrix() {
    let mut c = Counts::default();
    let mut admitted = 0;
    for mask in 0..=ZONES {
        let mut s = base(mask);
        let Some(plan) = admission(&s) else {
            assert_ne!(mask, ZONES);
            assert_eq!(read(&s, 5, 0, 0, true), Answer::Hot(10));
            continue;
        };
        admitted += 1;
        for first in [1, 2] {
            for step in 0..=7 {
                s = base(mask);
                advance(&mut s, plan, first, step);
                if step == 7 {
                    assert!(retire(&mut s, plan, 6, true, ZONES));
                }
                for homes in PAIRS {
                    for zones in (0u8..=ZONES).filter(|z| z.count_ones() >= 2) {
                        for i in 0..WIDTH {
                            let observed = read(&s, homes, zones, i, true);
                            let first_live = homes & (1 << first) != 0;
                            let expected = if step >= 6 || (step == 5 && first_live) {
                                c.served_retained += 1;
                                Answer::Retained(10 + i as u8)
                            } else if step >= 2 || (step == 1 && first_live) {
                                c.pending += 1;
                                Answer::Pending
                            } else {
                                c.served_hot += 1;
                                Answer::Hot(10 + i as u8)
                            };
                            assert_eq!(observed, expected);
                            c.observations += 1;
                            c.lost_common += u64::from(homes == 5);
                            assert_eq!(read(&s, homes, zones, i, false), Answer::Denied);
                            c.revoked += 1;
                        }
                    }
                    if step >= 6 {
                        for z in [0, 1, 2, 4, 8] {
                            assert_eq!(read(&s, homes, z, 0, true), Answer::Gap);
                            c.shared_blackouts += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(admitted, 1);
    for step in 0..=6 {
        for readback in [0, 2, 4, 6] {
            for withdrawn in [false, true] {
                for live in 0..=ZONES {
                    let mut s = base(ZONES);
                    let plan = admission(&s).unwrap();
                    advance(&mut s, plan, 1, step);
                    let ok = retire(&mut s, plan, readback, withdrawn, live);
                    assert_eq!(ok, step == 6 && readback == 6 && withdrawn && live == ZONES);
                    assert_eq!(s.homes[0].hot.is_none(), ok);
                    c.retire_checks += 1;
                    c.eligible += u64::from(ok);
                }
            }
        }
    }
    assert_eq!(c.eligible, 1);
    assert_eq!(c.observations, 2 * 8 * 3 * 11 * WIDTH as u64);
    assert_eq!(c.observations, c.served_hot + c.served_retained + c.pending);
    assert_eq!(c.observations, 3 * c.lost_common);
    assert_eq!(
        (c.served_hot, c.pending, c.served_retained),
        (704, 2112, 1408)
    );
    println!(
        "\nQOREDB_TRIAD_CUTS {}",
        json!({
            "schema":"qoredb-goals/triad-cuts/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"counts":c,
            "admission_masks":16,"admitted":admitted
        })
    );
}

#[test]
fn losing_coverage_is_not_a_negative_answer() {
    let mut s = base(ZONES);
    let good = admission(&s).unwrap();
    s.cold[3] = s.cold[0];
    assert!(admission(&s).is_none());
    s = base(ZONES);
    for zone in &mut s.cold {
        zone.packets[0][0] ^= 1;
    }
    assert!(admission(&s).is_none());
    // All the destination bytes, no selected binding; premature cleanup
    // at A leaves the surviving AC pair without the old authority.
    s = base(ZONES);
    s.homes[0].hot = None;
    assert_eq!(read(&s, 5, ZONES, 0, true), Answer::Gap);
    s = base(ZONES);
    advance(&mut s, good, 1, 6);
    let stale = Manifest {
        generation: 1,
        ..good
    };
    assert!(!retire(&mut s, stale, 6, true, ZONES));
    s.cold[1].checked = false;
    assert_eq!(read(&s, 5, 3, 0, true), Answer::Gap);
    assert!(!retire(&mut s, good, 6, true, ZONES));
    s.homes[2].seal.as_mut().unwrap().applied = 2;
    assert_eq!(read(&s, 5, ZONES, 0, true), Answer::Gap);
    let mut selected = base(ZONES);
    advance(&mut selected, good, 2, 6);
    for i in 0..3 {
        let mut damaged = selected.clone();
        damaged.homes[i].indexed = false;
        assert!(!retire(&mut damaged, good, 6, true, ZONES));
    }
    let mut wrong = selected.clone();
    wrong.homes[1].hot.as_mut().unwrap()[0] ^= 1;
    assert!(!retire(&mut wrong, good, 6, true, ZONES));
    let mut wrong = selected.clone();
    wrong.homes[0].vote = Some(stale);
    assert!(!retire(&mut wrong, good, 6, true, ZONES));
    let mut wrong = selected.clone();
    let proof = wrong.homes[2].seal.as_mut().unwrap();
    proof.applied = 5;
    proof.votes = 5;
    assert!(!retire(&mut wrong, good, 6, true, ZONES));
    assert!(retire(&mut selected, good, 6, true, ZONES));
    selected.cold[3].packets[0][0] ^= 1;
    assert_eq!(read(&selected, 5, 9, 0, true), Answer::Gap);
    assert_eq!(read(&selected, 5, 3, 0, true), Answer::Retained(10));
}

#[test]
fn directly_installed_predecessor_is_a_condition_of_admission() {
    let mut s = base(ZONES);
    let plan = admission(&s).unwrap();
    advance(&mut s, plan, 1, 5);
    // Only B has an installed proof. Without B every unresolved position
    // must remain charged even though all four storage roles are present.
    let direct = |s: &Sites| {
        (0..WIDTH).fold(0usize, |bits, i| {
            let answer = read(s, 5, ZONES, i, true);
            bits | (usize::from(matches!(answer, Answer::Retained(_))) << i)
        })
    };
    let full = (1usize << WIDTH) - 1;
    let before = direct(&s);
    assert_eq!(before, 0);
    advance(&mut s, plan, 1, 6);
    assert!(retire(&mut s, plan, 6, true, ZONES));
    let after = direct(&s);
    assert_eq!(after, full);
    for mask in 0..=full {
        let fits = |available: usize| {
            let union = (mask & !available) | (full << WIDTH);
            union.count_ones() <= WIDTH as u32
        };
        assert_eq!(fits(before), mask == 0);
        assert!(fits(after));
    }
}
