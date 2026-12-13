//! Common-failure groups: paired ambiguity witness, Pair4 lanes, Triple4 replicas.

use super::{code, data, gf};
use code::{Layout, PACKET, ROWS};
use data::Data;
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const GROUPS: [[usize; 2]; 4] = [[0, 1], [2, 3], [4, 5], [6, 7]];
const LANES: usize = 2;
const PAGES: usize = code::DATA_NODES * ROWS;
const SPAN: usize = PAGES / (2 * LANES);
const LAMBDA4: [u8; 4] = [1, 2, 3, 4];

fn lane_dir(root: &Path, zone: usize, lane: usize) -> PathBuf {
    root.join(format!("zone-{zone}"))
        .join(format!("lane-{lane}"))
}

fn page(data: &Data, lane: usize, index: usize) -> &[u8] {
    let id = lane + LANES * index;
    data.packet(id / ROWS, id % ROWS)
}

/// (4,2) systematic scalar code per lane: zones 0 and 1 carry data.
fn pair4_layout(data: &Data) -> Vec<Vec<Vec<Vec<u8>>>> {
    let mut zones = vec![vec![vec![vec![0u8; PACKET]; SPAN]; LANES]; 4];
    for lane in 0..LANES {
        for (zone, node) in zones.iter_mut().take(2).enumerate() {
            for (index, packet) in node[lane].iter_mut().enumerate() {
                *packet = page(data, lane, zone * SPAN + index).to_vec();
            }
        }
        for index in 0..SPAN {
            let mut parity_two = vec![0u8; PACKET];
            let mut parity_three = vec![0u8; PACKET];
            for offset in 0..PACKET {
                let first = zones[0][lane][index][offset];
                let second = zones[1][lane][index][offset];
                let sum = first ^ second;
                let weighted = gf::mul(LAMBDA4[0], first) ^ gf::mul(LAMBDA4[1], second);
                let third = gf::mul(
                    weighted ^ gf::mul(LAMBDA4[2], sum),
                    gf::inv(LAMBDA4[2] ^ LAMBDA4[3]),
                );
                parity_three[offset] = third;
                parity_two[offset] = sum ^ third;
            }
            zones[2][lane][index] = parity_two;
            zones[3][lane][index] = parity_three;
        }
    }
    zones
}

fn copies(
    root: &Path,
    zone: usize,
    lane: usize,
    packets: &[Vec<u8>],
    names: &[String],
) -> Result<()> {
    let dir = lane_dir(root, zone, lane);
    fs::create_dir_all(&dir)?;
    for (name, packet) in names.iter().zip(packets) {
        data::put(&dir.join(name), packet)?;
    }
    data::sync_dir(&dir)?;
    Ok(())
}

fn pair4_case(root: &Path, data: &Data, lost: usize, skip: usize) -> Result<Value> {
    data::fresh(root)?;
    let zones = pair4_layout(data);
    let mut equation_failures = 0usize;
    for (((lane0, lane1), lane2), lane3) in
        zones[0].iter().zip(&zones[1]).zip(&zones[2]).zip(&zones[3])
    {
        for (((packet0, packet1), packet2), packet3) in
            lane0.iter().zip(lane1).zip(lane2).zip(lane3)
        {
            for (((first, second), third), fourth) in
                packet0.iter().zip(packet1).zip(packet2).zip(packet3)
            {
                let sum = first ^ second ^ third ^ fourth;
                let weighted = [LAMBDA4[0], LAMBDA4[1], LAMBDA4[2], LAMBDA4[3]]
                    .iter()
                    .zip([first, second, third, fourth])
                    .fold(0u8, |acc, (&coefficient, &value)| {
                        acc ^ gf::mul(coefficient, value)
                    });
                if sum != 0 || weighted != 0 {
                    equation_failures += 1;
                }
            }
        }
    }
    if equation_failures != 0 {
        return Err("pair4 parity does not satisfy its equations".into());
    }
    let data_zones = (0..LANES).all(|lane| {
        (0..SPAN).all(|index| {
            zones[0][lane][index] == page(data, lane, index)
                && zones[1][lane][index] == page(data, lane, SPAN + index)
        })
    });
    if !data_zones {
        return Err("pair4 data zones differ from the canonical packets".into());
    }
    let names: Vec<String> = (0..SPAN).map(|index| format!("packet-{index}")).collect();
    for (zone, packets) in zones.iter().enumerate() {
        for (lane, lane_packets) in packets.iter().enumerate() {
            copies(root, zone, lane, lane_packets, &names)?;
        }
    }
    fs::remove_dir_all(root.join(format!("zone-{lost}")))?;
    fs::rename(
        root.join(format!("zone-{skip}")),
        root.join(format!("withheld-{skip}")),
    )?;
    data::sync_dir(root)?;

    let mut packets = [0usize; 4];
    let mut bytes = 0u64;
    let mut recovered = vec![vec![vec![0u8; PACKET]; SPAN]; LANES];
    let mut digest = Vec::new();
    for lane in 0..LANES {
        for index in 0..SPAN {
            let mut sum = vec![0u8; PACKET];
            let mut weighted = vec![0u8; PACKET];
            let mut survivors = Vec::new();
            for (zone, count) in packets.iter_mut().enumerate() {
                if zone == lost || zone == skip {
                    continue;
                }
                survivors.push(zone);
                let packet = fs::read(lane_dir(root, zone, lane).join(format!("packet-{index}")))?;
                if packet.len() != PACKET {
                    return Err("pair4 packet size".into());
                }
                *count += 1;
                bytes += packet.len() as u64;
                gf::xor_scaled(&mut sum, &packet, 1);
                gf::xor_scaled(&mut weighted, &packet, LAMBDA4[zone]);
            }
            if survivors.len() != 2 {
                return Err("pair4 needs two survivors".into());
            }
            let determinant = gf::inv(LAMBDA4[lost] ^ LAMBDA4[skip]);
            let mut lost_packet = vec![0u8; PACKET];
            let mut skip_packet = vec![0u8; PACKET];
            for offset in 0..PACKET {
                let value = gf::mul(
                    weighted[offset] ^ gf::mul(LAMBDA4[skip], sum[offset]),
                    determinant,
                );
                lost_packet[offset] = value;
                skip_packet[offset] = sum[offset] ^ value;
            }
            if lost_packet != zones[lost][lane][index] || skip_packet != zones[skip][lane][index] {
                return Err(format!("pair4 lane {lane} index {index} differs").into());
            }
            recovered[lane][index] = lost_packet.clone();
            digest.push(sha256_hex(&lost_packet));
        }
    }
    let flat: Vec<u8> = recovered.iter().flatten().flatten().copied().collect();
    fs::remove_dir_all(root)?;
    Ok(json!({"lost": lost, "skip": skip, "lanes": LANES,
        "reads": packets, "bytes": bytes, "sha256": sha256_hex(&flat),
        "packet_sha256": digest, "data_zones": data_zones,
        "equations_checked": LANES * SPAN * PACKET * 2, "restored": true}))
}

fn triple4_case(root: &Path, data: &Data, lost: usize, skip: usize) -> Result<Value> {
    data::fresh(root)?;
    let mut stored = 0usize;
    for lane in 0..LANES {
        for index in 0..PAGES / LANES {
            let owner_omitted = (lane + index) % 4;
            for zone in 0..4 {
                if zone == owner_omitted {
                    continue;
                }
                let dir = lane_dir(root, zone, lane);
                fs::create_dir_all(&dir)?;
                data::put(
                    &dir.join(format!("packet-{index}")),
                    page(data, lane, index),
                )?;
                stored += 1;
            }
        }
        for zone in 0..4 {
            data::sync_dir(&lane_dir(root, zone, lane))?;
        }
    }
    data::sync_dir(root)?;
    fs::remove_dir_all(root.join(format!("zone-{lost}")))?;
    fs::rename(
        root.join(format!("zone-{skip}")),
        root.join(format!("withheld-{skip}")),
    )?;
    data::sync_dir(root)?;

    let mut packets = [0usize; 4];
    let mut bytes = 0u64;
    let mut recovered = vec![];
    for lane in 0..LANES {
        for index in 0..PAGES / LANES {
            let omitted = (lane + index) % 4;
            if omitted == lost {
                continue;
            }
            let eligible: Vec<_> = (0..4)
                .filter(|&z| z != lost && z != skip && z != omitted)
                .collect();
            let zone = eligible[(index / 4) % eligible.len()];
            let path = lane_dir(root, zone, lane).join(format!("packet-{index}"));
            let packet = fs::read(path)?;
            if packet != page(data, lane, index) {
                return Err(format!("triple4 lane {lane} index {index} differs").into());
            }
            packets[zone] += 1;
            bytes += packet.len() as u64;
            recovered.extend_from_slice(&packet);
        }
    }
    if stored != 3 * PAGES
        || recovered.len() != PACKET * 3 * PAGES / 4
        || packets.iter().max() != Some(&(3 * PAGES / 8))
    {
        return Err("incomplete or unbalanced three-copy replacement".into());
    }
    fs::remove_dir_all(root)?;
    Ok(
        json!({"lost": lost, "skip": skip, "lanes": LANES, "stored_packets": stored,
        "reads": packets, "reads_total": packets.iter().sum::<usize>(), "bytes": bytes,
        "sha256": sha256_hex(&recovered), "restored": true}),
    )
}

/// Two valid codewords with identical surviving bytes and different lost bytes.
pub fn ambiguity(
    layout: Layout,
    data: &Data,
    lost_group: usize,
    skip_group: usize,
) -> Result<Value> {
    let nodes: Vec<usize> = GROUPS[lost_group]
        .iter()
        .chain(GROUPS[skip_group].iter())
        .copied()
        .collect();
    let cols = code::coords(&nodes);
    let eq = code::equations(layout.array());
    let block: Vec<Vec<u8>> = eq
        .iter()
        .map(|row| cols.iter().map(|&col| row[col]).collect())
        .collect();
    let rank = gf::rank(&block, cols.len());
    let basis = gf::nullspace(&block, cols.len());
    let witness = basis.first().ok_or("no paired-failure codeword")?.clone();
    let weight = witness.iter().filter(|&&value| value != 0).count();
    if weight == 0 {
        return Err("zero witness".into());
    }
    let mut lifted = [0u8; code::COLS];
    for (index, &col) in cols.iter().enumerate() {
        lifted[col] = witness[index];
    }
    let mut residual = vec![0u8; eq.len()];
    for (line, row) in eq.iter().enumerate() {
        residual[line] = row
            .iter()
            .enumerate()
            .fold(0u8, |acc, (col, &coefficient)| {
                acc ^ gf::mul(coefficient, lifted[col])
            });
    }
    if residual.iter().any(|&value| value != 0) {
        return Err("witness is not a codeword".into());
    }
    let mut difference = vec![vec![vec![0u8; PACKET]; ROWS]; code::NODES];
    let mut differing = 0usize;
    for (node, packets) in difference.iter_mut().enumerate() {
        for (row, packet) in packets.iter_mut().enumerate() {
            let coefficient = lifted[node * ROWS + row];
            if coefficient != 0 {
                packet.fill(coefficient);
                differing += 1;
            }
        }
    }
    let mut surviving_equal = true;
    for (node, packets) in difference.iter().enumerate() {
        if !nodes.contains(&node)
            && packets
                .iter()
                .any(|row| row.iter().any(|&value| value != 0))
        {
            surviving_equal = false;
        }
    }
    if !surviving_equal || differing == 0 {
        return Err("ambiguity witness does not separate the halves".into());
    }
    let mut second = vec![vec![vec![0u8; PACKET]; ROWS]; code::NODES];
    for node in 0..code::NODES {
        for row in 0..ROWS {
            for offset in 0..PACKET {
                second[node][row][offset] =
                    data.nodes[node][row][offset] ^ difference[node][row][offset];
            }
        }
    }
    let mut spot_checks = 0usize;
    for row in &eq {
        for offset in [0usize, 4095] {
            let mut value = 0u8;
            for node in 0..code::NODES {
                for packet_row in 0..ROWS {
                    let coefficient = row[node * ROWS + packet_row];
                    if coefficient != 0 {
                        value ^= gf::mul(coefficient, second[node][packet_row][offset]);
                    }
                }
            }
            if value == 0 {
                spot_checks += 1;
            }
        }
    }
    let canonical_flat: Vec<u8> = data.nodes.iter().flatten().flatten().copied().collect();
    let second_flat: Vec<u8> = second.iter().flatten().flatten().copied().collect();
    Ok(json!({
        "layout": layout.name(), "lost_group": lost_group, "skip_group": skip_group,
        "nodes": nodes, "rank": rank, "kernel_dim": cols.len() - rank,
        "witness_weight": weight,
        "witness_sha256": sha256_hex(&witness),
        "canonical_sha256": sha256_hex(&canonical_flat),
        "second_sha256": sha256_hex(&second_flat),
        "differing_lost_packets": differing,
        "surviving_bytes_equal": surviving_equal,
        "codeword_spot_checks": spot_checks,
        "second_is_codeword": spot_checks == 2 * eq.len()
    }))
}

pub fn run(root: &Path, scalar: &Data, array: &Data) -> Result<Value> {
    fs::create_dir_all(root.join("groups"))?;
    let mut ambiguity_rows = Vec::new();
    for (layout, data) in [(Layout::Scalar8, scalar), (Layout::Array8, array)] {
        for lost in 0..4 {
            for skip in 0..4 {
                if lost == skip {
                    continue;
                }
                ambiguity_rows.push(ambiguity(layout, data, lost, skip)?);
            }
        }
    }
    let mut pair4 = Vec::new();
    let mut triple4 = Vec::new();
    for lost in 0..4 {
        for skip in 0..4 {
            if lost == skip {
                continue;
            }
            let base = root.join(format!("groups/pair4-{lost}-{skip}"));
            pair4.push(pair4_case(&base, scalar, lost, skip)?);
            let base = root.join(format!("groups/triple4-{lost}-{skip}"));
            triple4.push(triple4_case(&base, scalar, lost, skip)?);
        }
    }
    fs::remove_dir(root.join("groups"))?;
    Ok(json!({"ambiguity": ambiguity_rows, "pair4": pair4, "triple4": triple4}))
}
