//! Offline re-creation of every digest, index and chronological claim.
//!
//! The verifier never calls a worker and never measures time.

use crate::controls::{self, CONTROL_GENERATION, KINDS};
use crate::record::{
    COMBOS, GENERATIONS, ISSUER, Lane, OWNER_A, OWNER_B, Probe, ROLES, Root, Row, VERIFY_SCHEMA,
    check_chronology, check_order, fold, hex,
};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::ingress::{BODY_BYTES, Leaf, Scope, Summary, body, root};
use serde::Serialize;
use std::fs;

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    ok: bool,
    probe_sha256: String,
    plan_sha256: String,
    protocol_sha256: String,
    rows: usize,
    generations: usize,
    widths: [u32; 2],
    pieces: [u32; 2],
    lane_digests: usize,
    role_roots: usize,
    full_indexes: usize,
    needle_matches: u64,
    controls: usize,
}

#[derive(Serialize)]
struct Failure {
    schema: &'static str,
    ok: bool,
    error: String,
}

pub fn verify_file(path: &str) -> (String, bool) {
    let result = (|| {
        let bytes = fs::read(path).map_err(|error| format!("cannot read the probe: {error}"))?;
        let probe: Probe = serde_json::from_slice(&bytes)
            .map_err(|error| format!("the probe does not match the frozen shape: {error}"))?;
        verify(&probe, &sha256_hex(&bytes))
    })();
    match result {
        Ok(report) => (
            serde_json::to_string(&report).expect("a report always serializes"),
            true,
        ),
        Err(error) => (
            serde_json::to_string(&Failure {
                schema: VERIFY_SCHEMA,
                ok: false,
                error,
            })
            .expect("a failure always serializes"),
            false,
        ),
    }
}

fn verify(probe: &Probe, probe_sha256: &str) -> Result<Report, String> {
    if probe.schema != crate::record::SCHEMA {
        return Err("wrong probe schema".into());
    }
    let plan_sha256 = sha256_hex(crate::PLAN);
    if plan_sha256 != crate::record::FROZEN_PLAN_SHA256 {
        return Err("the embedded plan is not the frozen 021 profile".into());
    }
    if probe.plan_sha256 != plan_sha256 {
        return Err("the probe does not bind the frozen plan".into());
    }
    let protocol_sha256 = sha256_hex(crate::PROTOCOL);
    if probe.protocol_sha256 != protocol_sha256 {
        return Err("the probe does not bind the frozen protocol".into());
    }
    if probe.qualification_evidence {
        return Err("a local CPU trial is not qualification evidence".into());
    }
    check_order(&probe.rows)?;
    let bodies: Vec<Vec<u8>> = (0..GENERATIONS as u64).map(body).collect();
    let scans: Vec<u64> = bodies.iter().map(|data| scan(data)).collect();
    let mut lane_digests = 0usize;
    let mut role_roots = 0usize;
    let mut full_indexes = 0usize;
    let mut needle_matches = 0u64;
    for row in &probe.rows {
        let generation = row.generation as usize;
        recreate_row_with(row, &bodies[generation], scans[generation])?;
        lane_digests += ROLES * row.k as usize;
        role_roots += ROLES;
        full_indexes += 1;
        needle_matches = needle_matches.saturating_add(scans[generation]);
    }
    let controls = verify_controls(&probe.controls)?;
    Ok(Report {
        schema: VERIFY_SCHEMA,
        ok: true,
        probe_sha256: probe_sha256.to_string(),
        plan_sha256,
        protocol_sha256,
        rows: probe.rows.len(),
        generations: GENERATIONS,
        widths: [COMBOS[0].0 as u32, COMBOS[2].0 as u32],
        pieces: [COMBOS[0].1 as u32, COMBOS[1].1 as u32],
        lane_digests,
        role_roots,
        full_indexes,
        needle_matches,
        controls,
    })
}

/// Recreate one row from its generation alone; used by small unit fixtures.
#[cfg(test)]
pub fn recreate_row(row: &Row) -> Result<(), String> {
    let data = body(row.generation);
    recreate_row_with(row, &data, scan(&data))
}

#[cfg(test)]
pub fn check_synthetic(probe: &Probe, probe_sha256: &str) -> Result<(), String> {
    verify(probe, probe_sha256).map(|_| ())
}

fn recreate_row_with(row: &Row, data: &[u8], scan: u64) -> Result<(), String> {
    check_chronology(row)?;
    let k = row.k as usize;
    let pieces = row.pieces as usize;
    let scope = Scope {
        object: 1,
        generation: row.generation,
    };
    let reference = root(scope, data, k).map_err(|message| message.to_string())?;
    if Root::of(&reference) != row.roots[ISSUER] {
        return Err("the issuer root is not the full-body index".into());
    }
    if row.roots[OWNER_A] != row.roots[ISSUER] || row.roots[OWNER_B] != row.roots[ISSUER] {
        return Err("an owner root differs from the issuer root".into());
    }
    if reference.count as u64 != scan {
        return Err("the reference root count disagrees with the full-body scan".into());
    }
    if !row.owners_agree {
        return Err("the round recorded disagreeing owners".into());
    }
    for role in 0..ROLES {
        if !row.roots[role].valid() {
            return Err("a recorded root is not a checked summary".into());
        }
        let nodes = recreate_role(&row.lanes[role], scope, data, k, pieces)?;
        let tree = fold(nodes)?;
        if Root::of(&tree) != row.roots[role] {
            return Err("a role's recreated tree disagrees with its root".into());
        }
        if tree.count as u64 != scan {
            return Err("a recreated tree count disagrees with the full-body scan".into());
        }
    }
    Ok(())
}

fn recreate_role(
    lanes: &[Lane],
    scope: Scope,
    data: &[u8],
    k: usize,
    pieces: usize,
) -> Result<Vec<Summary>, String> {
    let stripe = BODY_BYTES / k;
    let piece = stripe / pieces;
    let mut nodes = Vec::with_capacity(k);
    for (index, lane) in lanes.iter().enumerate() {
        let start = index * stripe;
        let mut leaf = Leaf::new(scope, start as u32);
        for part in 0..pieces {
            let from = start + part * piece;
            leaf.push(&data[from..from + piece])
                .map_err(|message| message.to_string())?;
        }
        let summary = leaf.finish().map_err(|message| message.to_string())?;
        if lane.digest != hex(&summary.digest) {
            return Err(format!("lane {index} does not recreate its digest"));
        }
        nodes.push(summary);
    }
    Ok(nodes)
}

fn verify_controls(controls: &[crate::record::Control]) -> Result<usize, String> {
    if controls.len() != KINDS.len() {
        return Err(format!(
            "expected {expected} negative controls, found {found}",
            expected = KINDS.len(),
            found = controls.len()
        ));
    }
    for (index, (control, kind)) in controls.iter().zip(KINDS).enumerate() {
        if control.name != kind || control.kind != kind {
            return Err(format!("control {index} is not the expected kind"));
        }
        if !control.rejected || control.generation != CONTROL_GENERATION {
            return Err(format!("control {kind} is not a recorded rejection"));
        }
        if !controls::evaluate_kind(kind)? {
            return Err(format!("control {kind} no longer fails its predicate"));
        }
    }
    Ok(controls.len())
}

/// Count every overlapping occurrence directly, independent of `ingress`.
fn scan(data: &[u8]) -> u64 {
    let mut count = 0u64;
    for window in data.windows(3) {
        if window == b"aba" {
            count += 1;
        }
    }
    count
}
