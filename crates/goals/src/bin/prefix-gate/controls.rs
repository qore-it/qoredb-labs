//! Deterministic rejection controls for the coordinator's authenticator. No
//! worker runs and no interval is timed: each control builds the deliveries a
//! fault would produce, so `verify` can recompute every verdict and digest from
//! scratch.

use crate::model::{self, Delivery, Digest32, OWNERS, Scope, WIDTHS};
use serde_json::{Value, json};

const GENERATION: u32 = 5;
const CORRUPT_BYTE: usize = 40_000;

pub const NAMES: [&str; 14] = [
    "honest",
    "arrival-permuted",
    "stale-receipt",
    "stale-body",
    "stale-position",
    "body-short",
    "body-long",
    "wrong-owner-identity",
    "wrong-stripe-identity",
    "duplicate-delivery",
    "absent-receipt",
    "two-agreeing-corrupt",
    "order-misplaced",
    "foreign-slot",
];

#[derive(Clone, Copy)]
enum Expected {
    Accept,
    Reject(&'static str),
}

impl Expected {
    fn code(self) -> Option<&'static str> {
        match self {
            Self::Accept => None,
            Self::Reject(code) => Some(code),
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Accept => "accepted",
            Self::Reject(_) => "rejected",
        }
    }
}

struct Scene {
    scope: Scope,
    trusted: Vec<u8>,
    expected: Vec<Digest32>,
}

fn base(k: usize, generation: u32) -> Scene {
    let scope = Scope {
        k: k as u32,
        generation,
        position: 4 * generation,
    };
    let trusted = model::body(generation);
    let expected = model::expect(scope, &trusted);
    Scene {
        scope,
        trusted,
        expected,
    }
}

fn honest(scope: Scope, bodies: &[Vec<u8>; OWNERS]) -> Vec<Delivery> {
    let k = scope.k as usize;
    let mut out = Vec::with_capacity(OWNERS * k);
    for (owner, body) in bodies.iter().enumerate() {
        for stripe in 0..k {
            out.push(Delivery {
                slot: (owner * k + stripe) as u32,
                receipt: model::receipt(scope, owner, stripe, body),
            });
        }
    }
    out
}

pub fn matrix() -> Result<Vec<Value>, String> {
    let mut rows = Vec::with_capacity(WIDTHS.len() * NAMES.len());
    for k in WIDTHS {
        rows.extend(run(k, GENERATION)?);
    }
    Ok(rows)
}

pub fn run(k: usize, generation: u32) -> Result<Vec<Value>, String> {
    let scene = base(k, generation);
    let copies = [model::body(generation), model::body(generation)];
    let honest_phase = honest(scene.scope, &copies);
    let mut rows = Vec::with_capacity(NAMES.len());

    rows.push(record(
        "honest",
        &scene,
        &copies,
        honest_phase.clone(),
        Expected::Accept,
    )?);

    let mut permuted = honest_phase.clone();
    permuted.reverse();
    rows.push(record(
        "arrival-permuted",
        &scene,
        &copies,
        permuted,
        Expected::Accept,
    )?);

    let stale = base(k, generation - 1);
    let stale_copies = [model::body(generation - 1), model::body(generation - 1)];
    rows.push(record(
        "stale-receipt",
        &scene,
        &stale_copies,
        honest(stale.scope, &stale_copies),
        Expected::Reject("binding"),
    )?);

    rows.push(record(
        "stale-body",
        &scene,
        &stale_copies,
        honest(scene.scope, &stale_copies),
        Expected::Reject("binding"),
    )?);

    let moved = Scope {
        position: scene.scope.position - 1,
        ..scene.scope
    };
    rows.push(record(
        "stale-position",
        &scene,
        &copies,
        honest(moved, &copies),
        Expected::Reject("binding"),
    )?);

    let mut short = [scene.trusted.clone(), scene.trusted.clone()];
    let mut long = [scene.trusted.clone(), scene.trusted.clone()];
    for body in &mut short {
        body.pop();
    }
    for body in &mut long {
        body.push(0);
    }
    rows.push(record(
        "body-short",
        &scene,
        &short,
        honest(scene.scope, &short),
        Expected::Reject("binding"),
    )?);
    rows.push(record(
        "body-long",
        &scene,
        &long,
        honest(scene.scope, &long),
        Expected::Reject("binding"),
    )?);

    let mut swapped_owner = Vec::with_capacity(honest_phase.len());
    let mut swapped_stripe = Vec::with_capacity(honest_phase.len());
    let width = scene.scope.k as usize;
    for owner in 0..OWNERS {
        for stripe in 0..width {
            let other = (owner + 1) % OWNERS;
            let slot = (owner * width + stripe) as u32;
            swapped_owner.push(Delivery {
                slot,
                receipt: model::receipt(scene.scope, other, stripe, &copies[other]),
            });
            swapped_stripe.push(Delivery {
                slot,
                receipt: model::receipt(scene.scope, owner, stripe + 1, &copies[owner]),
            });
        }
    }
    rows.push(record(
        "wrong-owner-identity",
        &scene,
        &copies,
        swapped_owner,
        Expected::Reject("binding"),
    )?);
    rows.push(record(
        "wrong-stripe-identity",
        &scene,
        &copies,
        swapped_stripe,
        Expected::Reject("binding"),
    )?);

    let mut duplicated = honest_phase.clone();
    duplicated.push(honest_phase[0]);
    rows.push(record(
        "duplicate-delivery",
        &scene,
        &copies,
        duplicated,
        Expected::Reject("duplicate"),
    )?);

    let absent = honest_phase[..honest_phase.len() - 1].to_vec();
    rows.push(record(
        "absent-receipt",
        &scene,
        &copies,
        absent,
        Expected::Reject("absent"),
    )?);

    let mut corrupt = [scene.trusted.clone(), scene.trusted.clone()];
    for body in &mut corrupt {
        body[CORRUPT_BYTE] ^= 1;
    }
    rows.push(record(
        "two-agreeing-corrupt",
        &scene,
        &corrupt,
        honest(scene.scope, &corrupt),
        Expected::Reject("binding"),
    )?);

    let mut misplaced = honest_phase.clone();
    misplaced.swap(0, 1);
    for (slot, delivery) in misplaced.iter_mut().enumerate() {
        delivery.slot = slot as u32;
    }
    rows.push(record(
        "order-misplaced",
        &scene,
        &copies,
        misplaced,
        Expected::Reject("binding"),
    )?);

    let mut foreign = honest_phase.clone();
    foreign.push(Delivery {
        slot: honest_phase.len() as u32,
        receipt: honest_phase[0].receipt,
    });
    rows.push(record(
        "foreign-slot",
        &scene,
        &copies,
        foreign,
        Expected::Reject("slot"),
    )?);

    if rows.len() != NAMES.len() {
        return Err("control matrix does not match its frozen names".into());
    }
    Ok(rows)
}

fn record(
    name: &'static str,
    scene: &Scene,
    bodies: &[Vec<u8>; OWNERS],
    deliveries: Vec<Delivery>,
    want: Expected,
) -> Result<Value, String> {
    let observed = model::authenticate(&scene.expected, &deliveries).err();
    if observed.map(model::Reject::code) != want.code() {
        return Err(format!(
            "control {name} at k={} observed {:?}",
            scene.scope.k, observed
        ));
    }
    let mut mismatches = vec![];
    for delivery in &deliveries {
        if let Some(expected) = scene.expected.get(delivery.slot as usize)
            && *expected != delivery.receipt
        {
            mismatches.push(json!({
                "slot": delivery.slot,
                "expected": model::hex(expected),
                "returned": model::hex(&delivery.receipt),
            }));
        }
    }
    let returned: Vec<Digest32> = deliveries.iter().map(|delivery| delivery.receipt).collect();
    Ok(json!({
        "control": name,
        "k": scene.scope.k,
        "generation": scene.scope.generation,
        "position": scene.scope.position,
        "expected": want.label(),
        "observed": if observed.is_some() { "rejected" } else { "accepted" },
        "reason": observed.map(model::Reject::code),
        "slot": observed.map(model::Reject::slot),
        "deliveries": deliveries.len(),
        "owner_body_bytes": bodies[0].len(),
        "body_sha256": model::body_digest(&bodies[0]),
        "expectations_sha256": model::receipts_digest(&scene.expected),
        "delivered_sha256": model::receipts_digest(&returned),
        "mismatches": mismatches,
        "content": content(scene, bodies),
    }))
}

fn content(scene: &Scene, bodies: &[Vec<u8>; OWNERS]) -> Value {
    let k = scene.scope.k as usize;
    let mut owners_agree = true;
    let mut differing = 0;
    for index in 0..k {
        let mut digests: [Digest32; OWNERS] = [[0u8; 32]; OWNERS];
        for owner in 0..OWNERS {
            let range = model::stripe_range(bodies[owner].len(), k, index);
            digests[owner] = model::content_digest(&bodies[owner][range]);
        }
        owners_agree &= digests.iter().all(|digest| *digest == digests[0]);
        let range = model::stripe_range(scene.trusted.len(), k, index);
        if digests[0] != model::content_digest(&scene.trusted[range]) {
            differing += 1;
        }
    }
    json!({"owners_agree": owners_agree, "stripes_differing_from_trusted": differing})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_control_reaches_its_expected_verdict() {
        for k in WIDTHS {
            let rows = run(k, GENERATION).unwrap();
            let names: Vec<&str> = rows
                .iter()
                .map(|row| row["control"].as_str().unwrap())
                .collect();
            assert_eq!(names, NAMES);
        }
        let all = matrix().unwrap();
        assert_eq!(all.len(), WIDTHS.len() * NAMES.len());
    }

    #[test]
    fn agreeing_corrupt_bodies_still_lack_the_issuer_binding() {
        let rows = run(4, GENERATION).unwrap();
        let row = rows
            .iter()
            .find(|row| row["control"] == "two-agreeing-corrupt")
            .unwrap();
        assert_eq!(row["observed"], "rejected");
        assert_eq!(row["reason"], "binding");
        assert_eq!(row["content"]["owners_agree"], true);
        assert!(
            row["content"]["stripes_differing_from_trusted"]
                .as_u64()
                .unwrap()
                >= 1
        );
        assert_ne!(row["delivered_sha256"], row["expectations_sha256"]);
    }

    #[test]
    fn honest_deliveries_stay_accepted_when_the_arrival_order_changes() {
        let rows = run(8, GENERATION).unwrap();
        let honest = &rows[0];
        let permuted = &rows[1];
        assert_eq!(honest["delivered_sha256"], honest["expectations_sha256"]);
        assert_ne!(
            permuted["delivered_sha256"],
            permuted["expectations_sha256"]
        );
        for row in [honest, permuted] {
            assert_eq!(row["observed"], "accepted");
            assert_eq!(row["reason"], Value::Null);
            assert_eq!(row["mismatches"], json!([]));
        }
    }
}
