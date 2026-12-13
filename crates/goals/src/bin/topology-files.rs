//! Physical packet experiment for the frozen Topology 019 layouts.
#[path = "topology-files/code.rs"]
mod code;
#[path = "topology-files/data.rs"]
mod data;
#[path = "topology-files/gf.rs"]
mod gf;
#[path = "topology-files/groups.rs"]
mod groups;
#[path = "topology-files/interrupt.rs"]
mod interrupt;
#[path = "topology-files/pairs.rs"]
mod pairs;

use code::{COLS, Layout, NODES, ROWS};
use data::Manifest;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/topology-plan.json");
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/topology-protocol.md");
const PACKET: usize = code::PACKET;

fn main() -> std::result::Result<(), Box<dyn Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.as_slice() {
        [dir] => study(Path::new(dir)),
        [mode, dir, digest] if mode == "install" => interrupt::child(Path::new(dir), digest),
        _ => Err("usage: topology-files FRESH_DIR | install PAIR_DIR CASE_DIGEST".into()),
    }
}

fn plan_checks(plan: &Value) -> Result<(), Box<dyn Error>> {
    let check = |name: &str, expected: usize| -> Result<(), Box<dyn Error>> {
        let actual = plan[name].as_u64().ok_or("missing plan field")? as usize;
        if actual != expected {
            return Err(format!("plan {name} is {actual}, protocol says {expected}").into());
        }
        Ok(())
    };
    check("sites", NODES)?;
    check("required", 5)?;
    check("helpers", 6)?;
    check("rows", ROWS)?;
    check("field", 285)?;
    check("packet_bytes", PACKET)?;
    if plan["diagonal"] != json!((0..NODES).map(code::lambda).collect::<Vec<_>>())
        || plan["layouts"] != json!(["Triple4", "Pair4", "Triple8", "Scalar8", "Array8", "Local8"])
    {
        return Err("plan layout order differs".into());
    }
    Ok(())
}

fn equation_checks(layout: Layout, data: &data::Data) -> Value {
    let eq = code::equations(layout.array());
    let mut checked = 0usize;
    let mut failures = 0usize;
    for offset in 0..PACKET {
        for row in &eq {
            let mut total = 0u8;
            for (node, packets) in data.nodes.iter().enumerate() {
                for (packet_row, packet) in packets.iter().enumerate() {
                    let coefficient = row[node * ROWS + packet_row];
                    if coefficient != 0 {
                        total ^= gf::mul(coefficient, packet[offset]);
                    }
                }
            }
            checked += 1;
            if total != 0 {
                failures += 1;
            }
        }
    }
    json!({"offsets": PACKET, "equations_checked": checked, "failures": failures})
}

type FiveTable = Vec<Option<Vec<u32>>>;

fn five_sets(
    out: &Path,
    layout: Layout,
    data: &data::Data,
) -> Result<(FiveTable, Vec<Value>), Box<dyn Error>> {
    let eq = code::equations(layout.array());
    let dir = out.join(format!("five-{}", layout.name()));
    data::fresh(&dir)?;
    for (node, packets) in data.nodes.iter().enumerate() {
        data::write_zone(&dir, node, packets)?;
    }
    let manifest = Manifest::of(layout, data);
    data::write_manifest(&dir, &manifest)?;
    let mut table: Vec<Option<Vec<u32>>> = (0..256).map(|_| None).collect();
    let mut rows = Vec::new();
    for mask in 0..256u32 {
        if mask.count_ones() != 5 {
            continue;
        }
        let keep: Vec<usize> = (0..NODES).filter(|node| mask >> node & 1 == 1).collect();
        let missing: Vec<usize> = (0..NODES).filter(|node| mask >> node & 1 == 0).collect();
        let mut reads = Vec::new();
        for &node in &keep {
            for row in 0..ROWS {
                reads.push(data::read_packet(&dir, node, row)?);
            }
        }
        let op = code::operator(&eq, &code::coords(&missing), &code::coords(&keep))
            .map_err(|error| format!("five-node set {keep:?} is not a basis: {error}"))?;
        let recovered = op.apply(&reads);
        let mut digests = Vec::new();
        for (index, packet) in recovered.iter().enumerate() {
            let node = missing[index / ROWS];
            let row = index % ROWS;
            manifest.check(node, row, packet)?;
            if packet != &data.nodes[node][row] {
                return Err(format!("five-node set {keep:?} recovered wrong bytes").into());
            }
            digests.push(sha256_hex(packet));
        }
        let weights = op.weights();
        let mut counts = vec![u32::MAX; COLS];
        for (target, weight) in op.targets.iter().zip(&weights) {
            counts[*target] = *weight as u32;
        }
        let expansion_min = op
            .targets
            .iter()
            .zip(&weights)
            .filter(|(coord, _)| missing.contains(&(**coord / ROWS)))
            .map(|(_, weight)| *weight)
            .min()
            .unwrap_or(0);
        let expansion_max = op
            .targets
            .iter()
            .zip(&weights)
            .map(|(_, weight)| *weight)
            .max()
            .unwrap_or(0);
        table[mask as usize] = Some(counts);
        rows.push(json!({
            "keep": keep, "missing": missing,
            "reads": keep.len() * ROWS, "packets": recovered.len(),
            "digests": digests,
            "expansion_min": expansion_min, "expansion_max": expansion_max
        }));
    }
    fs::remove_dir_all(&dir)?;
    Ok((table, rows))
}

fn helper_floor(layout: Layout) -> Value {
    let eq = code::equations(layout.array());
    let mut four_fail = true;
    let mut five_ok = true;
    for missing in 0..NODES {
        let four_keep: Vec<usize> = (0..NODES)
            .filter(|node| *node != missing && *node != (missing + 1) % NODES)
            .take(4)
            .collect();
        let five_keep: Vec<usize> = (0..NODES).filter(|node| *node != missing).take(5).collect();
        four_fail &= code::operator(&eq, &[missing * ROWS], &code::coords(&four_keep)).is_err();
        five_ok &= code::operator(&eq, &[missing * ROWS], &code::coords(&five_keep)).is_ok();
    }
    json!({"four_zones_determine": !four_fail, "five_zones_determine": five_ok,
        "missing_nodes": NODES, "row": 0})
}

fn study(out: &Path) -> std::result::Result<(), Box<dyn Error>> {
    let plan: Value = serde_json::from_slice(PLAN)?;
    plan_checks(&plan)?;
    data::fresh(out)?;
    let clobber_refused = data::fresh(out).is_err();

    let scalar = data::canonical(Layout::Scalar8);
    let array = data::canonical(Layout::Array8);
    if scalar.nodes[..5] != array.nodes[..5] {
        return Err("different source words".into());
    }

    let mut tables = Vec::new();
    let mut five_rows = Vec::new();
    let mut equation_rows = Vec::new();
    for (layout, data) in [(Layout::Scalar8, &scalar), (Layout::Array8, &array)] {
        let checks = equation_checks(layout, data);
        let floor = helper_floor(layout);
        if checks["failures"] != 0
            || floor["four_zones_determine"] != false
            || floor["five_zones_determine"] != true
        {
            return Err("parity or access check failed".into());
        }
        equation_rows.push(json!({"layout":layout.name(),"checks":checks,"helper_floor":floor}));
        let (table, rows) = five_sets(out, layout, data)?;
        tables.push((layout, table));
        for row in rows {
            let mut row = row;
            row["layout"] = json!(layout.name());
            five_rows.push(row);
        }
    }

    let mut rows = Vec::new();
    let mut raw_reads = 0u64;
    let mut raw_bytes = 0u64;
    for (layout, data) in [(Layout::Scalar8, &scalar), (Layout::Array8, &array)] {
        let table = &tables
            .iter()
            .find(|(name, _)| *name == layout)
            .expect("table")
            .1;
        let manifest = Manifest::of(layout, data);
        for lost in 0..NODES {
            for skip in 0..NODES {
                if lost == skip {
                    continue;
                }
                let row = pairs::run(out, layout, data, &manifest, table, lost, skip)?;
                raw_reads += row["total_packets"].as_u64().ok_or("missing read count")?;
                raw_bytes += row["total_bytes"].as_u64().ok_or("missing byte count")?;
                rows.push(row);
            }
        }
    }

    let groups = groups::run(out, &scalar, &array)?;
    let interruptions: Vec<Value> = rows
        .iter()
        .filter(|row| row["interruption"].is_object())
        .map(|row| row["interruption"].clone())
        .collect();

    let canonical = json!({
        "data_sha256": sha256_hex(&scalar.nodes[..5].concat().concat()),
        "Scalar8": scalar.nodes.iter().map(|node| sha256_hex(&node.concat())).collect::<Vec<_>>(),
        "Array8": array.nodes.iter().map(|node| sha256_hex(&node.concat())).collect::<Vec<_>>(),
        "nodes": NODES, "packets_per_node": ROWS, "packet_bytes": PACKET,
        "packet_sha256": {
            "Scalar8": scalar.nodes.iter().map(|node| node.iter().map(|p| sha256_hex(p)).collect::<Vec<_>>()).collect::<Vec<_>>(),
            "Array8": array.nodes.iter().map(|node| node.iter().map(|p| sha256_hex(p)).collect::<Vec<_>>()).collect::<Vec<_>>()
        }
    });
    let report = json!({
        "schema": "qoredb-topology/files/v1",
        "qualification_evidence": false,
        "plan_sha256": sha256_hex(PLAN),
        "protocol_sha256": sha256_hex(PROTOCOL),
        "plan": {"sites": NODES, "required": 5, "helpers": 6, "rows": ROWS,
            "field": 285, "packet_bytes": PACKET,
            "layouts": ["Triple4", "Pair4", "Triple8", "Scalar8", "Array8", "Local8"],
            "sizes_pb": plan["sizes_pb"].clone()},
        "field": 285,
        "layouts": ["Scalar8", "Array8"],
        "canonical": canonical,
        "equation_checks": equation_rows,
        "code": {
            "lambda": (0..NODES).map(code::lambda).collect::<Vec<u8>>(),
            "equations": 3 * ROWS,
            "columns": COLS,
            "rank": 3 * ROWS,
            "diagonal": [0, 2, 4, 6, 8, 10, 12, 14],
            "array_off_diagonal": "row r gets one at r XOR 2^(node/2) when bit node/2 of r equals node mod 2"
        },
        "five_node_sets": five_rows,
        "rows": rows,
        "groups": groups,
        "interruptions": interruptions,
        "counts": {"pair_rows": rows.len(), "five_node_sets": five_rows.len(),
            "group_pairs": 12, "interrupted_cases": interruptions.len(),
            "raw_reads": raw_reads, "point_requests": rows.len() * 80,
            "raw_bytes": raw_bytes,
            "setup_packets": NODES * ROWS * rows.len()},
        "controls": {"clobber_refused": clobber_refused},
        "limits": [
            "logical packet reads, not measured device seeks or latency",
            "one filesystem; no independent media or host failure",
            "generated deterministic data, not an owner workload or authorized history",
            "exact bytes are not authorization to serve, a vote, or a distributed commit",
            "whole-node reads follow the frozen 6x8 and 5x16 schemes; only the single-packet and five-zone floors check cheaper access",
            "costs exclude CPU, billing, energy, cache contention and repair of a shared pool"
        ]
    });
    let bytes = serde_json::to_vec(&report)?;
    data::put(&out.join("files.json"), &bytes)?;
    data::sync_dir(out)?;
    println!("{}", String::from_utf8(bytes)?);
    Ok(())
}
