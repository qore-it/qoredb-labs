//! One physical two-loss case: real removal, selective raw reads, direct checks.

use super::{code, data, gf, interrupt};
use code::{Layout, PACKET, ROWS};
use data::{Data, Manifest, ReadLog};
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{fs, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// One packet recovered from helper rows; returns the packet and read count.
fn point(
    root: &Path,
    layout: Layout,
    log: &mut ReadLog,
    row: usize,
    missing: usize,
    other: usize,
) -> Result<(Vec<u8>, usize)> {
    let helpers: Vec<usize> = code::survivors(missing, other);
    let used = match layout {
        Layout::Array8 => helpers.clone(),
        Layout::Scalar8 => helpers[..5].to_vec(),
    };
    let coefs = code::point_coefs(layout, missing, other, &used);
    let mut out = vec![0u8; PACKET];
    for (helper, coef) in used.iter().zip(&coefs) {
        let packet = log.read(root, *helper, row)?;
        gf::xor_scaled(&mut out, &packet, *coef);
    }
    Ok((out, used.len()))
}

pub fn run(
    root: &Path,
    layout: Layout,
    data: &Data,
    manifest: &Manifest,
    five: &[Option<Vec<u32>>],
    lost: usize,
    skip: usize,
) -> Result<Value> {
    let dir = root.join(format!("pair-{}-{lost}-{skip}", layout.name()));
    data::fresh(&dir)?;
    for (node, packets) in data.nodes.iter().enumerate() {
        data::write_zone(&dir, node, packets)?;
    }
    let manifest_bytes = data::write_manifest(&dir, manifest)?;
    let mut setup_reads = 0usize;
    for (node, packets) in data.nodes.iter().enumerate() {
        for (row, expected) in packets.iter().enumerate() {
            let bytes = data::read_packet(&dir, node, row)?;
            manifest.check(node, row, &bytes)?;
            if &bytes != expected {
                return Err(format!("packet {node}/{row} differs from the written bytes").into());
            }
            setup_reads += 1;
        }
    }

    for row in 0..ROWS {
        fs::remove_file(data::packet_path(&dir, lost, row))?;
    }
    data::sync_dir(&data::zone_dir(&dir, lost))?;
    fs::rename(
        data::zone_dir(&dir, skip),
        dir.join(format!("withheld-{skip}")),
    )?;
    data::sync_dir(&dir)?;
    let removal = data::read_packet(&dir, lost, 0).is_err();
    let withholding = data::read_packet(&dir, skip, 0).is_err();
    if !removal || !withholding {
        return Err("failed to isolate absent nodes".into());
    }

    let scheme = code::Scheme::build(layout, lost, skip);
    let eq = code::equations(layout.array());
    let known = scheme.reads();
    let op = code::operator(&eq, &code::coords(&[lost]), &known)?;
    let mut log = ReadLog::new();
    let mut reads = Vec::with_capacity(known.len());
    for &coord in &known {
        reads.push(log.read(&dir, coord / ROWS, coord % ROWS)?);
    }
    let recovered = op.apply(&reads);
    if recovered.len() != ROWS {
        return Err("repair produced the wrong packet count".into());
    }
    for (row, packet) in recovered.iter().enumerate() {
        manifest
            .check(lost, row, packet)
            .map_err(|e| format!("repair {lost}/{row}: {e}"))?;
    }
    let repair_sha256 = sha256_hex(&recovered.concat());
    if recovered
        .iter()
        .enumerate()
        .any(|(row, p)| p != data.packet(lost, row))
    {
        return Err(format!("repaired bytes differ for {}{lost}/{skip}", layout.name()).into());
    }

    let mut points = Vec::with_capacity(code::DATA_NODES * ROWS);
    let mut point_log = ReadLog::new();
    let mut point_sha = Vec::with_capacity(code::DATA_NODES * ROWS);
    for zone in 0..code::DATA_NODES {
        for row in 0..ROWS {
            if zone == lost || zone == skip {
                let other = if zone == lost { skip } else { lost };
                let (packet, count) = point(&dir, layout, &mut point_log, row, zone, other)?;
                manifest
                    .check(zone, row, &packet)
                    .map_err(|e| format!("point {zone}/{row}: {e}"))?;
                if packet != data.packet(zone, row) {
                    return Err(format!("point {zone}/{row} differs").into());
                }
                point_sha.push(sha256_hex(&packet));
                points.push(count);
            } else {
                let packet = point_log.read(&dir, zone, row)?;
                manifest
                    .check(zone, row, &packet)
                    .map_err(|e| format!("point {zone}/{row}: {e}"))?;
                point_sha.push(sha256_hex(&packet));
                points.push(1);
            }
        }
    }

    let mut floor = u32::MAX;
    let mut below = 0usize;
    let scheme_count = match layout {
        Layout::Array8 => 6,
        Layout::Scalar8 => 5,
    };
    let survivors: Vec<usize> = code::survivors(lost, skip);
    for omit in 0..survivors.len() {
        let mut keep = survivors.clone();
        keep.remove(omit);
        let mask = keep.iter().fold(0u8, |acc, &node| acc | (1 << node));
        let counts = five[mask as usize]
            .as_ref()
            .ok_or("missing five-node basis")?;
        for target in [lost, skip] {
            for row in 0..ROWS {
                let weight = counts[target * ROWS + row];
                floor = floor.min(weight);
                if weight < scheme_count {
                    below += 1;
                }
            }
        }
    }
    if floor == u32::MAX || below != 0 {
        return Err("unverified or suboptimal point scheme".into());
    }

    let helper_reads = scheme.per_helper();
    if log.rows.iter().map(Vec::len).ne(helper_reads) {
        return Err("actual raw reads disagree".into());
    }
    let run_counts = log.run_counts();
    let mut control_reads = 0usize;
    let controls = negative(&dir, layout, data, manifest, lost, skip, &mut control_reads)?;

    let mut evidence = Value::Null;
    if interrupt::selected(layout, lost, skip) {
        evidence = interrupt::exercise(&dir, layout, lost, skip, &manifest_bytes, data)?;
    }

    let point_packets = point_log.packets;
    let points_digest = sha256_hex(&serde_json::to_vec(&points)?);
    let answers_digest = sha256_hex(point_sha.concat().as_bytes());
    let dir_digest = sha256_hex(&manifest_bytes);
    fs::remove_dir_all(&dir)?;

    Ok(json!({
        "layout": layout.name(),
        "lost": lost,
        "skip": skip,
        "reads": helper_reads,
        "runs": run_counts,
        "points": points,
        "scheme": {"helpers": scheme.helpers, "rows": scheme.rows, "packets": scheme.packets(),
            "selection": match layout { Layout::Array8 => Some(json!({"bit": lost / 2, "value": lost % 2})), Layout::Scalar8 => None }},
        "repair_packets": log.packets,
        "repair_bytes": log.bytes,
        "point_packets": point_packets,
        "point_bytes": point_log.bytes,
        "total_packets": log.packets + point_packets,
        "total_bytes": log.bytes + point_log.bytes,
        "control_packets": control_reads,
        "setup_packets": setup_reads,
        "repair_sha256": repair_sha256,
        "points_sha256": points_digest,
        "lost_packet_sha256": sha256_hex(data.packet(lost, 0)),
        "manifest_sha256": dir_digest,
        "point_answers_sha256": answers_digest,
        "removal": removal,
        "withholding": withholding,
        "five_zone_floor": floor,
        "five_zone_below_scheme": below,
        "controls": controls,
        "interruption": evidence,
        "restored": true
    }))
}

fn negative(
    dir: &Path,
    layout: Layout,
    data: &Data,
    manifest: &Manifest,
    lost: usize,
    skip: usize,
    reads: &mut usize,
) -> Result<Value> {
    let row = 0usize;
    let other = skip;
    let helpers: Vec<usize> = code::survivors(lost, other);
    let used = match layout {
        Layout::Array8 => helpers.clone(),
        Layout::Scalar8 => helpers[..5].to_vec(),
    };
    let coefs = code::point_coefs(layout, lost, other, &used);
    let pick = (0..used.len())
        .find(|&index| coefs[index] != 0)
        .ok_or("no usable coefficient")?;
    let helper = used[pick];
    let path = data::packet_path(dir, helper, row);
    let original = fs::read(&path)?;
    let recover = |reads: &mut usize| -> Result<Vec<u8>> {
        let mut out = vec![0u8; PACKET];
        for (node, coef) in used.iter().zip(&coefs) {
            let packet = data::read_packet(dir, *node, row)?;
            *reads += 1;
            gf::xor_scaled(&mut out, &packet, *coef);
        }
        Ok(out)
    };
    let corrupt = {
        let mut bytes = original.clone();
        bytes[7] ^= 1;
        data::put(&path, &bytes)?;
        let result = recover(reads).and_then(|packet| {
            manifest
                .check(lost, row, &packet)
                .map_err(|e| format!("neg: {e}").into())
        });
        data::put(&path, &original)?;
        result.is_err()
    };
    let missing = {
        fs::remove_file(&path)?;
        let result = recover(reads);
        data::put(&path, &original)?;
        result.is_err()
    };
    let misplaced = {
        let wrong = data::read_packet(dir, used[(pick + 1) % used.len()], row)?;
        data::put(&path, &wrong)?;
        let result = recover(reads).and_then(|packet| {
            manifest
                .check(lost, row, &packet)
                .map_err(|e| format!("neg: {e}").into())
        });
        data::put(&path, &original)?;
        result.is_err()
    };
    let manifest_rejected = {
        let mut tampered = manifest.bytes();
        let needle = manifest.digests[lost][row].as_bytes();
        let position = tampered
            .windows(needle.len())
            .position(|window| window == needle)
            .ok_or("manifest digest not found")?;
        tampered[position] ^= 1;
        let parsed: Manifest = serde_json::from_slice(&tampered)?;
        let packet = recover(reads)?;
        parsed.check(lost, row, &packet).is_err()
    };
    if !corrupt || !missing || !misplaced || !manifest_rejected {
        return Err("a damaged packet was accepted".into());
    }
    for (row, packet) in data.nodes[helper].iter().enumerate() {
        manifest.check(helper, row, packet)?;
    }
    Ok(
        json!({"corrupt_rejected":corrupt,"missing_rejected":missing,
        "misplaced_rejected":misplaced,"manifest_rejected":manifest_rejected}),
    )
}
