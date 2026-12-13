//! Small rounds and negative fixtures for the local CPU trial.

use super::controls;
use super::predicates::{bind, central_compare, resident_check};
use super::record::{
    Lane, Probe, Row, WIDTHS, check_chronology, check_lane, check_order, expected_combo, fold, hex,
    piece_bytes,
};
use super::round;
use super::verify;
use super::worker::Group;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::{BODY_BYTES, Leaf, Scope, body, root};

fn scope(generation: u64) -> Scope {
    Scope {
        object: 1,
        generation,
    }
}

#[test]
fn frozen_inputs_are_bound() {
    assert_eq!(
        sha256_hex(super::PLAN),
        "666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2"
    );
    assert_eq!(
        super::record::FROZEN_PLAN_SHA256,
        "666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2"
    );
    assert_eq!(sha256_hex(super::PROTOCOL).len(), 64);
}

#[test]
fn rotation_visits_every_combo() {
    for generation in 0..super::record::GENERATIONS {
        for slot in 0..super::record::COMBOS.len() {
            let combo = expected_combo(generation, slot);
            let direct = super::record::COMBOS[(slot + generation) % super::record::COMBOS.len()];
            assert_eq!(combo, direct);
        }
    }
    assert!(check_order(&[]).is_err());
}

#[test]
fn predicates_reject_stale_and_partial_roots() {
    let data = body(1);
    let good = root(scope(1), &data, WIDTHS[0]).unwrap();
    bind(&good, scope(1)).unwrap();
    assert!(bind(&good, scope(2)).is_err());
    resident_check(&[good, good, good], scope(1)).unwrap();
    let stale = root(scope(2), &data, WIDTHS[0]).unwrap();
    assert!(resident_check(&[good, good, stale], scope(1)).is_err());
    assert!(central_compare(&good, &[good]).is_err());
    assert!(central_compare(&good, &[good, stale]).is_err());
}

#[test]
fn controls_reject_every_malformed_artifact() {
    for control in controls::evaluate().unwrap() {
        assert!(control.rejected);
        assert!(controls::evaluate_kind(&control.kind).unwrap());
    }
    assert!(controls::evaluate_kind("not_a_control").is_err());
}

#[test]
fn one_piece_lane_below_schedule_is_rejected() {
    let lane = Lane {
        starts: vec![],
        first_ns: piece_bytes(WIDTHS[0], 25) - 1,
        last_ns: super::record::stripe_bytes(WIDTHS[0]),
        finish_ns: super::record::stripe_bytes(WIDTHS[0]),
        digest: "00".repeat(32),
    };
    assert!(check_lane(&lane, WIDTHS[0], 25).is_err());
}

#[test]
fn verifier_accepts_one_internally_consistent_full_probe() {
    let probe = synthetic_probe();
    verify::check_synthetic(&probe, &"0".repeat(64)).unwrap();

    let mut reordered = probe.clone();
    reordered.rows.swap(0, 4);
    assert!(verify::check_synthetic(&reordered, &"0".repeat(64)).is_err());

    let mut digested = probe.clone();
    digested.rows[10].lanes[2][0].digest = "00".repeat(32);
    assert!(verify::check_synthetic(&digested, &"0".repeat(64)).is_err());

    let mut resident = probe.clone();
    resident.rows[10].resident_prepare_ns = resident.rows[10].prepare_ns + 1;
    assert!(verify::check_synthetic(&resident, &"0".repeat(64)).is_err());

    let mut controls = probe.clone();
    controls.controls.pop();
    assert!(verify::check_synthetic(&controls, &"0".repeat(64)).is_err());

    let mut plan = probe.clone();
    plan.plan_sha256 = "0".repeat(64);
    assert!(verify::check_synthetic(&plan, &"0".repeat(64)).is_err());

    let text = serde_json::to_string(&probe).unwrap();
    assert!(text.starts_with(r#"{"schema":"qoredb-ingress/probe/v1","plan_sha256":"#));
    assert!(text.contains(r#""qualification_evidence":false"#));
    for key in [
        r#""rows":"#,
        r#""controls":"#,
        r#""k":"#,
        r#""pieces":"#,
        r#""generation":"#,
        r#""warmup":"#,
        r#""local_ns":"#,
        r#""joined_ns":"#,
        r#""resident_ns":"#,
        r#""issuer_ns":"#,
    ] {
        assert!(text.contains(key), "missing {key}");
    }
    let parsed: Probe = serde_json::from_str(&text).unwrap();
    assert_eq!(parsed, probe);
}

fn synthetic_probe() -> Probe {
    let mut rows = Vec::with_capacity(super::record::GENERATIONS * super::record::COMBOS.len());
    for generation in 0..super::record::GENERATIONS {
        for slot in 0..super::record::COMBOS.len() {
            let (k, pieces) = expected_combo(generation, slot);
            rows.push(synthetic_row(k, pieces, generation as u64));
        }
    }
    Probe {
        schema: super::record::SCHEMA.into(),
        plan_sha256: sha256_hex(super::PLAN),
        protocol_sha256: sha256_hex(super::PROTOCOL),
        qualification_evidence: false,
        rows,
        controls: controls::evaluate().unwrap(),
    }
}

fn synthetic_row(k: usize, pieces: usize, generation: u64) -> Row {
    let scope = scope(generation);
    let data = body(generation);
    let stripe = BODY_BYTES / k;
    let piece = stripe / pieces;
    let mut nodes = Vec::with_capacity(k);
    let mut lanes = Vec::with_capacity(k);
    for index in 0..k {
        let start = index * stripe;
        let mut leaf = Leaf::new(scope, start as u32);
        for part in 0..pieces {
            leaf.push(&data[start + part * piece..][..piece]).unwrap();
        }
        let summary = leaf.finish().unwrap();
        lanes.push(Lane {
            starts: (1..=pieces).map(|j| (j * piece) as u64).collect(),
            first_ns: piece_bytes(k, pieces),
            last_ns: super::record::stripe_bytes(k),
            finish_ns: super::record::stripe_bytes(k),
            digest: hex(&summary.digest),
        });
        nodes.push(summary);
    }
    let summary = fold(nodes.clone()).unwrap();
    let root = super::record::Root::of(&summary);
    let mut level = vec![super::record::stripe_bytes(k) + 1];
    for _ in 0..super::record::depth(k) {
        level.push(level.last().copied().unwrap() + 1);
    }
    let ready = level.last().copied().unwrap() + 1;
    let compare = ready + 1;
    let joined = ready + 2;
    Row {
        k: k as u32,
        pieces: pieces as u32,
        generation,
        warmup: generation == 0,
        local_ns: compare,
        joined_ns: joined,
        resident_ns: 5,
        issuer_ns: ready,
        local_debit_ns: compare + 160,
        joined_debit_ns: joined + 160,
        resident_debit_ns: 165,
        issuer_debit_ns: ready + 160,
        prepare_ns: 100,
        arm_ns: 100,
        resident_prepare_ns: 50,
        ready_ns: [ready, ready],
        compare_ns: [compare, compare],
        bind_ns: [1, 1, 1],
        level_ns: [level.clone(), level.clone(), level],
        lanes: [lanes.clone(), lanes.clone(), lanes],
        roots: [root.clone(), root.clone(), root],
        owners_agree: true,
    }
}

#[test]
fn tiny_rounds_recreate_from_scratch() {
    let mut narrow = Group::spawn(WIDTHS[0]).unwrap();
    let mut wide = Group::spawn(WIDTHS[1]).unwrap();
    let mut rows = Vec::new();
    for (k, generation, pieces) in [
        (WIDTHS[0], 0u64, 25usize),
        (WIDTHS[0], 1, 1),
        (WIDTHS[1], 2, 25),
        (WIDTHS[1], 2, 1),
    ] {
        let group = if k == WIDTHS[0] {
            &mut narrow
        } else {
            &mut wide
        };
        let row: Row = round(group, k, pieces, generation).unwrap();
        check_chronology(&row).unwrap();
        verify::recreate_row(&row).unwrap();
        rows.push(row);
    }
    assert!(check_order(&rows).is_err());

    let mut digested = rows[1].clone();
    digested.lanes[1][0].digest = "11".repeat(32);
    assert!(verify::recreate_row(&digested).is_err());

    let mut early = rows[1].clone();
    early.lanes[0][0].first_ns = piece_bytes(WIDTHS[0], 1) - 1;
    assert!(check_chronology(&early).is_err());

    let mut voted = rows[1].clone();
    voted.compare_ns[0] = voted.ready_ns[0].saturating_sub(1);
    assert!(check_chronology(&voted).is_err());

    let mut stale_root = rows[1].clone();
    stale_root.roots[2].generation += 1;
    assert!(verify::recreate_row(&stale_root).is_err());
}
