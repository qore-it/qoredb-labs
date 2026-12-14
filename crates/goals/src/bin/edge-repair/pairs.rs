//! Ordered two-loss cases, single-symbol access and the four-site witness.

use crate::codes::{self, NODES, Operator, ROWS, SLOTS};
use crate::store::{self, ReadLog, Shape, Stripe};
use crate::t019::code::COLS;
use crate::t019::gf;
use qoredb_goals::edge;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const ROUTE_GROUPS: [[usize; 2]; 4] = [[0, 1], [2, 3], [4, 5], [6, 7]];
pub const GROUP_PAIRS: usize = 12;

/// Cached Array8 operators; each frame is solved once from the frozen equations.
pub struct Ops {
    eq: Vec<Vec<u8>>,
    node: Vec<Option<Operator>>,
    five: Vec<Option<Operator>>,
}

impl Ops {
    pub fn new() -> Ops {
        Ops {
            eq: codes::equations(),
            node: (0..NODES * NODES).map(|_| None).collect(),
            five: (0..256 * NODES).map(|_| None).collect(),
        }
    }

    pub fn equations(&self) -> &[Vec<u8>] {
        &self.eq
    }

    fn node(&mut self, lost: usize, skip: usize) -> Result<&Operator> {
        let key = lost * NODES + skip;
        if self.node[key].is_none() {
            self.node[key] = Some(codes::node_operator(&self.eq, lost, skip)?);
        }
        Ok(self.node[key].as_ref().expect("cached operator"))
    }

    fn five(&mut self, lost: usize, keep: &[usize]) -> Result<&Operator> {
        let mask = keep.iter().fold(0usize, |acc, &node| acc | (1 << node));
        let key = mask * NODES + lost;
        if self.five[key].is_none() {
            self.five[key] = Some(codes::five_operator(&self.eq, lost, keep)?);
        }
        Ok(self.five[key].as_ref().expect("cached operator"))
    }
}

pub struct Reader<'a> {
    root: &'a Path,
    shapes: [Shape; 2],
    absent: [Option<(usize, usize)>; 2],
    pub logs: [ReadLog; 2],
}

impl<'a> Reader<'a> {
    pub fn new(root: &'a Path, shapes: [Shape; 2], absent: [Option<(usize, usize)>; 2]) -> Self {
        Reader {
            root,
            shapes,
            absent,
            logs: [ReadLog::new(), ReadLog::new()],
        }
    }

    pub fn symbol(&mut self, stripe: usize, node: usize, row: usize) -> Result<Vec<u8>> {
        if let Some((lost, skip)) = self.absent[stripe]
            && (node == lost || node == skip)
        {
            return Err("algorithm read an absent zone".into());
        }
        let shape = self.shapes[stripe];
        let payload = store::read_symbol(self.root, shape, node, row)?;
        self.logs[stripe].record(node, row, shape.physical());
        Ok(payload)
    }
}

pub(super) fn isolate(root: &Path, stripes: &[Stripe; 2], lost: usize, skip: usize) -> Result<()> {
    for stripe in stripes {
        let base = root.join(stripe.shape.name);
        fs::rename(
            base.join(format!("zone-{lost}")),
            base.join(format!("absent-{lost}")),
        )?;
        fs::rename(
            base.join(format!("zone-{skip}")),
            base.join(format!("withheld-{skip}")),
        )?;
        store::sync_dir(&base)?;
    }
    for stripe in stripes {
        if store::read_symbol(root, stripe.shape, lost, 0).is_ok()
            || store::read_symbol(root, stripe.shape, skip, 0).is_ok()
        {
            return Err("an isolated zone is still readable".into());
        }
    }
    Ok(())
}

pub(super) fn restore(root: &Path, stripes: &[Stripe; 2], lost: usize, skip: usize) -> Result<()> {
    for stripe in stripes {
        let base = root.join(stripe.shape.name);
        fs::rename(
            base.join(format!("absent-{lost}")),
            base.join(format!("zone-{lost}")),
        )?;
        fs::rename(
            base.join(format!("withheld-{skip}")),
            base.join(format!("zone-{skip}")),
        )?;
        store::sync_dir(&base)?;
    }
    for stripe in stripes {
        if store::read_symbol(root, stripe.shape, lost, 0)? != *stripe.symbol(lost, 0) {
            return Err("a restored zone differs".into());
        }
    }
    Ok(())
}

fn packet(reader: &mut Reader, stripe: usize, coords: &[usize]) -> Result<Vec<Vec<u8>>> {
    let mut reads = Vec::with_capacity(coords.len());
    for &coord in coords {
        reads.push(reader.symbol(stripe, coord / ROWS, coord % ROWS)?);
    }
    Ok(reads)
}

pub fn measure(
    stripes: &[Stripe; 2],
    lost: usize,
    skip: usize,
    ops: &mut Ops,
    reader: &mut Reader,
    catalog: &[u8],
) -> Result<Value> {
    let mut reports = Vec::with_capacity(2);
    let mut actual = [vec![], vec![]];
    for (index, stripe) in stripes.iter().enumerate() {
        let width = stripe.shape.inner;
        let before = reader.logs[index].clone();
        let mut symbol_hasher = Sha256::new();
        let mut direct = 0usize;
        let mut points = 0usize;
        for slot in 0..SLOTS {
            let node = slot / ROWS;
            let row = slot % ROWS;
            let payload = if node == lost || node == skip {
                points += 1;
                let other = if node == lost { skip } else { lost };
                let helpers = codes::survivors(node, other);
                let coefs = codes::point_coefs(node, other);
                let mut reads = Vec::with_capacity(helpers.len());
                for &helper in &helpers {
                    reads.push(reader.symbol(index, helper, row)?);
                }
                let mut out = codes::apply(&[coefs], &reads, width);
                out.pop().expect("one recovered symbol")
            } else {
                direct += 1;
                reader.symbol(index, node, row)?
            };
            if payload != *stripe.symbol(node, row) {
                return Err(
                    format!("{} slot {slot} recovered wrong bytes", stripe.shape.name).into(),
                );
            }
            symbol_hasher.update(&payload);
            if slot < stripe.shape.origins {
                actual[index].push(payload);
            }
        }
        let repair_coords = codes::node_reads(lost, skip);
        let reads = packet(reader, index, &repair_coords)?;
        let operator = ops.node(lost, skip)?;
        let recovered = codes::apply(&operator.coefs, &reads, width);
        let mut lost_hasher = Sha256::new();
        for (row, packet) in recovered.iter().enumerate() {
            if *packet != *stripe.symbol(lost, row) {
                return Err(format!("{} lost row {row} differs", stripe.shape.name).into());
            }
            lost_hasher.update(packet);
        }
        let pool = codes::survivors(lost, skip);
        let mut fallback_reads = 0usize;
        for omit in 0..pool.len() {
            let keep: Vec<usize> = pool
                .iter()
                .copied()
                .enumerate()
                .filter(|(position, _)| *position != omit)
                .map(|(_, node)| node)
                .collect();
            let operator = ops.five(lost, &keep)?;
            let coords = codes::coords(&keep);
            fallback_reads += coords.len();
            let reads = packet(reader, index, &coords)?;
            let recovered = codes::apply(&operator.coefs, &reads, width);
            for (row, packet) in recovered.iter().enumerate() {
                if *packet != *stripe.symbol(lost, row) {
                    return Err(
                        format!("{} five-helper row {row} differs", stripe.shape.name).into(),
                    );
                }
            }
        }
        let packets = reader.logs[index].packets - before.packets;
        let bytes = reader.logs[index].bytes - before.bytes;
        reports.push(json!({
            "name": stripe.shape.name,
            "inner": width,
            "symbol_checks": SLOTS,
            "direct_reads": direct,
            "point_symbols": points,
            "point_reads": points * codes::HELPERS,
            "repair_reads": repair_coords.len(),
            "fallback_subsets": pool.len(),
            "fallback_reads": fallback_reads,
            "selection": codes::selection(lost),
            "helper_rows": reader.logs[index].rows,
            "runs": reader.logs[index].run_counts(),
            "reads": packets,
            "bytes": bytes,
            "symbol_sha256": store::hex(symbol_hasher.finalize().as_slice()),
            "lost_sha256": store::hex(lost_hasher.finalize().as_slice())
        }));
    }
    let reads = reader.logs[0].packets + reader.logs[1].packets;
    let bytes = reader.logs[0].bytes + reader.logs[1].bytes;
    let served = crate::api::degraded(
        &actual[0],
        actual[1].first().ok_or("lost locator")?,
        catalog,
    )?;
    Ok(json!({
        "lost": lost,
        "skip": skip,
        "stripes": {"bundle": reports[0].clone(), "directory": reports[1].clone()},
        "reads": reads,
        "bytes": bytes,
        "symbols_checked": 2 * SLOTS,
        "served_sha256":served,
        "restored": true
    }))
}

pub fn all(
    root: &Path,
    stripes: &[Stripe; 2],
    ops: &mut Ops,
    catalog: &[u8],
) -> Result<Vec<Value>> {
    let mut rows = Vec::with_capacity(NODES * (NODES - 1));
    for lost in 0..NODES {
        for skip in 0..NODES {
            if lost == skip {
                continue;
            }
            isolate(root, stripes, lost, skip)?;
            let mut reader = Reader::new(
                root,
                [stripes[0].shape, stripes[1].shape],
                [Some((lost, skip)), Some((lost, skip))],
            );
            let outcome = measure(stripes, lost, skip, ops, &mut reader, catalog);
            restore(root, stripes, lost, skip)?;
            rows.push(outcome?);
        }
    }
    Ok(rows)
}

/// One 4-row frame: the surviving bytes cannot determine the removed sites.
pub fn ambiguity(stripe: &Stripe) -> Result<Vec<Value>> {
    let eq = codes::equations();
    let width = stripe.shape.inner;
    let canonical: Vec<u8> = stripe.payload.iter().flatten().flatten().copied().collect();
    let canonical_sha256 = qoredb_goals::canonical::sha256_hex(&canonical);
    let mut rows = Vec::with_capacity(GROUP_PAIRS);
    for (first, group) in ROUTE_GROUPS.iter().enumerate() {
        for (second, second_group) in ROUTE_GROUPS.iter().enumerate() {
            if first == second {
                continue;
            }
            let nodes: Vec<usize> = group.iter().chain(second_group.iter()).copied().collect();
            let cols = codes::coords(&nodes);
            let block: Vec<Vec<u8>> = eq
                .iter()
                .map(|row| cols.iter().map(|&col| row[col]).collect())
                .collect();
            let rank = gf::rank(&block, cols.len());
            let basis = gf::nullspace(&block, cols.len());
            let witness = basis.first().ok_or("no paired-failure codeword")?.clone();
            let weight = witness.iter().filter(|&&value| value != 0).count();
            let mut lifted = [0u8; COLS];
            for (index, &col) in cols.iter().enumerate() {
                lifted[col] = witness[index];
            }
            for row in &eq {
                let total = row
                    .iter()
                    .enumerate()
                    .fold(0u8, |acc, (col, &coefficient)| {
                        acc ^ gf::mul(coefficient, lifted[col])
                    });
                if total != 0 {
                    return Err("witness is not a codeword".into());
                }
            }
            let mut surviving_equal = true;
            let mut differing = 0usize;
            let mut second_hasher = Sha256::new();
            for node in 0..NODES {
                for row in 0..ROWS {
                    let coefficient = lifted[node * ROWS + row];
                    if coefficient != 0 {
                        differing += 1;
                        if !nodes.contains(&node) {
                            surviving_equal = false;
                        }
                    }
                    let mut packet = Vec::with_capacity(width);
                    for &value in stripe.symbol(node, row) {
                        packet.push(value ^ coefficient);
                    }
                    second_hasher.update(&packet);
                }
            }
            if !surviving_equal || differing == 0 {
                return Err("ambiguity witness does not separate the halves".into());
            }
            let mut spot_checks = 0usize;
            for row in &eq {
                for offset in [0usize, width - 1] {
                    let total = row
                        .iter()
                        .enumerate()
                        .fold(0u8, |acc, (col, &coefficient)| {
                            let value = stripe.symbol(col / ROWS, col % ROWS)[offset] ^ lifted[col];
                            acc ^ gf::mul(coefficient, value)
                        });
                    spot_checks += usize::from(total == 0);
                }
            }
            rows.push(json!({
                "lost_group": first,
                "skip_group": second,
                "nodes": nodes,
                "rank": rank,
                "kernel_dim": cols.len() - rank,
                "witness_weight": weight,
                "witness_sha256": qoredb_goals::canonical::sha256_hex(&witness),
                "canonical_sha256": canonical_sha256,
                "second_sha256": store::hex(second_hasher.finalize().as_slice()),
                "differing_lost_packets": differing,
                "surviving_bytes_equal": surviving_equal,
                "codeword_spot_checks": spot_checks,
                "second_is_codeword": spot_checks == 2 * eq.len()
            }));
        }
    }
    Ok(rows)
}

/// Four helpers can never span one missing symbol; report how many rows reject it.
pub fn four_helper_floor(ops: &Ops) -> usize {
    let mut rejected = 0usize;
    for lost in 0..NODES {
        let pool = codes::survivors(lost, (lost + 1) % NODES);
        let keep: Vec<usize> = pool.iter().copied().take(4).collect();
        for row in 0..ROWS {
            let target = [lost * ROWS + row];
            if crate::t019::code::operator(ops.equations(), &target, &codes::coords(&keep)).is_err()
            {
                rejected += 1;
            }
        }
    }
    rejected
}

pub fn counts(rows: &[Value], pages: &Value, interruption: &Value, stripes: &[Stripe; 2]) -> Value {
    let mut direct = 0u64;
    let mut points = 0u64;
    let mut fallback_reads = 0u64;
    let mut charged_reads = 0u64;
    let mut charged = 0u64;
    for row in rows {
        charged_reads += row["reads"].as_u64().unwrap_or(0);
        charged += row["bytes"].as_u64().unwrap_or(0);
        for name in ["bundle", "directory"] {
            let stripe = &row["stripes"][name];
            direct += stripe["direct_reads"].as_u64().unwrap_or(0);
            points += stripe["point_symbols"].as_u64().unwrap_or(0);
            fallback_reads += stripe["fallback_reads"].as_u64().unwrap_or(0);
        }
    }
    json!({
        "pairs": rows.len(),
        "expected_pairs": NODES * (NODES - 1),
        "systematic_symbols": rows.len() * 2 * SLOTS,
        "degraded_page_answers":rows.len()*edge::PAGES*edge::VIEWS,
        "direct_reads": direct,
        "point_symbols": points,
        "point_reads": points * codes::HELPERS as u64,
        "node_recovered_packets": rows.len() * 2 * ROWS,
        "repair_reads": rows.len() * 2 * codes::HELPERS * 8,
        "fallback_subsets": rows.len() * 2 * codes::HELPERS,
        "fallback_reads": fallback_reads,
        "fallback_packets": rows.len() * 2 * codes::HELPERS * ROWS,
        "charged_reads": charged_reads,
        "charged_bytes": charged,
        "api_record_reads": edge::PAGES + 1,
        "api_bytes": edge::PAGES as u64 * stripes[0].shape.physical() as u64
            + stripes[1].shape.physical() as u64,
        "total_charged_bytes": charged
            + edge::PAGES as u64 * stripes[0].shape.physical() as u64
            + stripes[1].shape.physical() as u64,
        "stripe_physical_bytes": (stripes[0].shape.physical() + stripes[1].shape.physical())
            * NODES * ROWS,
        "views": edge::VIEWS,
        "pages": edge::PAGES,
        "records": stripes[0].shape.origins,
        "page_calls": pages["authorized_calls"],
        "revoked_calls": pages["revoked_calls"],
        "interrupt_revoked_calls": interruption["revoked_calls"],
        "interrupt_authorized_calls": interruption["authorized_calls"],
        "records_recovered": stripes[0].shape.origins
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_route_groups_leave_only_four_sites() {
        let mut seen = std::collections::BTreeSet::new();
        for group in ROUTE_GROUPS {
            assert_eq!(group.len(), 2);
            for node in group {
                assert!(seen.insert(node));
            }
        }
        assert_eq!(seen.len(), NODES);
        assert_eq!(GROUP_PAIRS, 4 * 3);
    }
}
