//! Ordered two-zone losses, limited helper reads and byte-exact reconstruction.

use crate::codes::{self, NODES, Operator, ROWS, SLOTS};
use crate::inputs::Fixture;
use crate::store::{self, ReadLog, Shape, Stripe};
use crate::t024::code;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// Cached Array8 operators; each frame is solved once from the frozen equations.
pub struct NodeOps {
    eq: Vec<Vec<u8>>,
    node: Vec<Option<Operator>>,
    five: Vec<Option<Operator>>,
}

impl NodeOps {
    pub fn new() -> NodeOps {
        NodeOps {
            eq: codes::equations(),
            node: (0..NODES * NODES).map(|_| None).collect(),
            five: (0..256 * NODES).map(|_| None).collect(),
        }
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

    /// Four helpers plus three missing nodes cannot determine one lost packet.
    pub fn four_helper_floor(&mut self) -> usize {
        let mut rejected = 0usize;
        for lost in 0..NODES {
            let pool = codes::survivors(lost, (lost + 1) % NODES);
            let keep: Vec<usize> = pool.iter().copied().take(4).collect();
            let coords = codes::coords(&keep);
            for row in 0..ROWS {
                let target = [lost * ROWS + row];
                if code::operator(&self.eq, &target, &coords).is_err() {
                    rejected += 1;
                }
            }
        }
        rejected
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

fn isolate(root: &Path, stripes: &[Stripe; 2], lost: usize, skip: usize) -> Result<()> {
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

fn restore(root: &Path, stripes: &[Stripe; 2], lost: usize, skip: usize) -> Result<()> {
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

fn expected<'a>(stripe: &'a Stripe, source: &'a [Vec<u8>], slot: usize) -> Result<&'a [u8]> {
    if slot < stripe.origins {
        return Ok(source
            .get(slot)
            .ok_or_else(|| format!("{} has no origin {slot}", stripe.shape.name))?
            .as_slice());
    }
    Ok(stripe.symbol(slot / ROWS, slot % ROWS))
}

fn packets(reader: &mut Reader, stripe: usize, coords: &[usize]) -> Result<Vec<Vec<u8>>> {
    let mut reads = Vec::with_capacity(coords.len());
    for &coord in coords {
        reads.push(reader.symbol(stripe, coord / ROWS, coord % ROWS)?);
    }
    Ok(reads)
}

pub fn measure(
    stripes: &[Stripe; 2],
    sources: &[Vec<Vec<u8>>; 2],
    lost: usize,
    skip: usize,
    ops: &mut NodeOps,
    reader: &mut Reader,
    anchor: Option<&[u8]>,
) -> Result<Value> {
    let mut actual = [vec![], vec![]];
    let mut reports = Vec::with_capacity(2);
    let mut reads = 0usize;
    let mut bytes = 0u64;
    for (index, stripe) in stripes.iter().enumerate() {
        let width = stripe.shape.inner;
        let before = reader.logs[index].clone();
        let mut recovered = Sha256::new();
        let mut origin = Sha256::new();
        let mut direct = 0usize;
        let mut point = 0usize;
        for slot in 0..SLOTS {
            let node = slot / ROWS;
            let row = slot % ROWS;
            let payload = if node == lost || node == skip {
                point += 1;
                let other = if node == lost { skip } else { lost };
                let helpers = codes::survivors(node, other);
                if helpers.len() != codes::HELPERS {
                    return Err("a two-zone loss must leave six helpers".into());
                }
                let coefs = codes::point_coefs(node, other);
                let mut values = Vec::with_capacity(helpers.len());
                for &helper in &helpers {
                    values.push(reader.symbol(index, helper, row)?);
                }
                let mut out = codes::apply(std::slice::from_ref(&coefs), &values, width);
                out.pop().ok_or("point recovery returned no symbol")?
            } else {
                direct += 1;
                reader.symbol(index, node, row)?
            };
            let want = expected(stripe, &sources[index], slot)?;
            if payload != want {
                return Err(format!(
                    "{} slot {slot} recovered wrong bytes under {lost}/{skip}",
                    stripe.shape.name
                )
                .into());
            }
            recovered.update(&payload);
            origin.update(want);
            if slot < stripe.origins {
                actual[index].push(payload);
            }
        }

        let mut node_reads = 0usize;
        let mut node_recovered = 0usize;
        for &node in &[lost, skip] {
            let other = if node == lost { skip } else { lost };
            let coords = codes::node_reads(node, other);
            if coords.len() != codes::HELPERS * 8 {
                return Err("an Array8 node repair must read six selected row sets".into());
            }
            node_reads += coords.len();
            let operator = ops.node(node, other)?;
            let values = packets(reader, index, &coords)?;
            let recovered_rows = codes::apply(&operator.coefs, &values, width);
            if recovered_rows.len() != ROWS {
                return Err("a node repair returned the wrong row count".into());
            }
            for (row, packet) in recovered_rows.iter().enumerate() {
                if *packet != *stripe.symbol(node, row) {
                    return Err(format!(
                        "{} node {node} row {row} was not reconstructed under {lost}/{skip}",
                        stripe.shape.name
                    )
                    .into());
                }
                node_recovered += 1;
            }
        }

        let pool = codes::survivors(lost, skip);
        if pool.len() != codes::HELPERS {
            return Err("a two-zone loss must leave six helpers".into());
        }
        let mut fallback_reads = 0usize;
        let mut fallback_recovered = 0usize;
        for omit in 0..codes::HELPERS {
            let keep: Vec<usize> = pool
                .iter()
                .copied()
                .enumerate()
                .filter(|(position, _)| *position != omit)
                .map(|(_, node)| node)
                .collect();
            let coords = codes::coords(&keep);
            let operator = ops.five(lost, &keep)?;
            if coords.len() != 5 * ROWS {
                return Err("a five-helper fallback must read five whole nodes".into());
            }
            fallback_reads += coords.len();
            let values = packets(reader, index, &coords)?;
            let recovered_rows = codes::apply(&operator.coefs, &values, width);
            for (row, packet) in recovered_rows.iter().enumerate() {
                if *packet != *stripe.symbol(lost, row) {
                    return Err(format!(
                        "{} five-helper fallback failed at row {row} under {lost}/{skip}",
                        stripe.shape.name
                    )
                    .into());
                }
                fallback_recovered += 1;
            }
        }

        let charged = reader.logs[index].packets - before.packets;
        let charged_bytes = reader.logs[index].bytes - before.bytes;
        reads += charged;
        bytes += charged_bytes;
        reports.push(json!({
            "name": stripe.shape.name,
            "inner": width,
            "slots": SLOTS,
            "origins": stripe.origins,
            "direct_symbols": direct,
            "point_symbols": point,
            "point_reads": point * codes::HELPERS,
            "node_recovered": node_recovered,
            "node_reads": node_reads,
            "fallback_subsets": codes::HELPERS,
            "fallback_recovered": fallback_recovered,
            "fallback_reads": fallback_reads,
            "reads": charged,
            "bytes": charged_bytes,
            "runs": reader.logs[index].run_counts(),
            "recovered_sha256": store::hex(recovered.finalize().as_slice()),
            "origin_sha256": store::hex(origin.finalize().as_slice()),
            "verified": true
        }));
    }
    Ok(json!({
        "lost": lost,
        "selection":anchor.map(|root|crate::selection::check(root,&actual)).transpose()?,
        "skip": skip,
        "stripes": {"data": reports[0].clone(), "aux": reports[1].clone()},
        "reads": reads,
        "bytes": bytes,
        "direct_symbols": reports
            .iter()
            .map(|report| report["direct_symbols"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "degraded_symbols": reports
            .iter()
            .map(|report| report["point_symbols"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        "degraded_nodes": 2u64,
        "symbols_checked": 2 * SLOTS,
        "absent_zones_refused": true
    }))
}

pub fn all(
    root: &Path,
    stripes: &[Stripe; 2],
    sources: &[Vec<Vec<u8>>; 2],
    ops: &mut NodeOps,
    anchor: &[u8],
) -> Result<Vec<Value>> {
    let shapes = [stripes[0].shape, stripes[1].shape];
    let mut rows = Vec::with_capacity(NODES * (NODES - 1));
    for lost in 0..NODES {
        for skip in 0..NODES {
            if lost == skip {
                continue;
            }
            isolate(root, stripes, lost, skip)?;
            let mut reader = Reader::new(root, shapes, [Some((lost, skip)), Some((lost, skip))]);
            let outcome = measure(stripes, sources, lost, skip, ops, &mut reader, Some(anchor));
            restore(root, stripes, lost, skip)?;
            rows.push(outcome?);
        }
    }
    Ok(rows)
}

pub fn counts(rows: &[Value], fixture: &Fixture, stripes: &[Stripe; 2]) -> Value {
    let mut direct = 0u64;
    let mut point = 0u64;
    let mut node_recovered = 0u64;
    let mut node_reads = 0u64;
    let mut fallback_recovered = 0u64;
    let mut fallback_reads = 0u64;
    let mut charged_reads = 0u64;
    let mut charged = 0u64;
    for row in rows {
        charged_reads += row["reads"].as_u64().unwrap_or(0);
        charged += row["bytes"].as_u64().unwrap_or(0);
        for name in ["data", "aux"] {
            let stripe = &row["stripes"][name];
            direct += stripe["direct_symbols"].as_u64().unwrap_or(0);
            point += stripe["point_symbols"].as_u64().unwrap_or(0);
            node_recovered += stripe["node_recovered"].as_u64().unwrap_or(0);
            node_reads += stripe["node_reads"].as_u64().unwrap_or(0);
            fallback_recovered += stripe["fallback_recovered"].as_u64().unwrap_or(0);
            fallback_reads += stripe["fallback_reads"].as_u64().unwrap_or(0);
        }
    }
    let source_bytes =
        fixture.data_file_bytes + fixture.index_bytes + fixture.feed_bytes + fixture.anchor_bytes;
    let stored = (stripes[0].shape.physical() + stripes[1].shape.physical()) * NODES * ROWS;
    json!({
        "pairs": rows.len(),
        "expected_pairs": NODES * (NODES - 1),
        "symbols_checked": rows.len() * 2 * SLOTS,
        "direct_symbols": direct,
        "point_symbols": point,
        "point_reads": point * codes::HELPERS as u64,
        "node_recovered": node_recovered,
        "node_reads": node_reads,
        "fallback_subsets": rows.len() * 2 * codes::HELPERS,
        "fallback_recovered": fallback_recovered,
        "fallback_reads": fallback_reads,
        "charged_reads": charged_reads,
        "charged_bytes": charged,
        "installed_symbols": 2 * NODES * ROWS,
        "stripe_stored_bytes": stored,
        "install_check_symbols": 2 * NODES * ROWS,
        "install_check_bytes": stored,
        "source_read_bytes": source_bytes,
        "total_read_bytes": charged + stored as u64 + source_bytes as u64,
        "data_physical": stripes[0].shape.physical(),
        "aux_physical": stripes[1].shape.physical(),
        "data_records": fixture.data.len(),
        "index_pages": fixture.index_pages,
        "feed_pages": fixture.feed.len(),
        "aux_origins": fixture.aux.len(),
        "aux_padding_slots": SLOTS - fixture.aux.len(),
        "data_file_bytes": fixture.data_file_bytes,
        "index_bytes": fixture.index_bytes,
        "feed_bytes": fixture.feed_bytes,
        "anchor_bytes": fixture.anchor_bytes
    })
}

pub fn limits(floor: usize, fixture: &Fixture, stripes: &[Stripe; 2]) -> Vec<String> {
    let mut limits = vec![
        "one filesystem: losing a zone renames its directory; this is not independent media, host or domain failure".to_string(),
        "two of eight zones are absent; the 019 four-site ambiguity bound is unchanged and not retested".to_string(),
        "slot equality with the original records proves bytes only, not selection, authorization, a vote or a publish".to_string(),
        format!(
            "one of {} stored {}-record stripes is coded; the other {} are read only for guard discipline",
            crate::inputs::STRIPES,
            stripes[0].origins,
            crate::inputs::STRIPES - 1
        ),
        "input records are guarded at their global ordinal; installed symbols are guarded at their stripe position".to_string(),
        "a records file guarded per stripe instead of at the global ordinal would be refused".to_string(),
        "plan_records_match compares to the superseded Edge 023 body, not the admitted temporal records".to_string(),
        "index.bin and feed.bin carry no outer guard; their installed coded symbols do".to_string(),
        "the selection uses one external trusted anchor, not an authority election".to_string(),
        "one key, first 20 pages of the inherited and three divergent bands".to_string(),
        format!(
            "index.bin pages ({}) and {} feed pages share one {}-slot {}-byte stripe",
            fixture.index_pages,
            fixture.feed.len(),
            SLOTS,
            stripes[1].shape.inner
        ),
        format!(
            "auxiliary padding is deterministic SHA-256; {} duplicate real pages are counted, not replaced",
            fixture.index_duplicates + fixture.feed_duplicates
        ),
        format!(
            "four helpers reject {floor} of {} row recoveries, matching 019; five helpers plus a third absent node are required for a full node",
            NODES * ROWS
        ),
        "verify enforces absence logically; only the install run physically renames zones".to_string(),
        "installation, grant changes and costs are tested separately".to_string(),
        format!(
            "one {} B auxiliary stripe covers at most {} index pages; a larger index is refused rather than silently omitted",
            stripes[1].shape.inner,
            SLOTS - 5
        ),
    ];
    if fixture.aux.len() == SLOTS {
        limits.push(
            "the auxiliary stripe has no padding slots: the feed and index fill all 80 origins"
                .to_string(),
        );
    }
    limits
}

#[cfg(test)]
#[path = "pairs_tests.rs"]
mod tests;
