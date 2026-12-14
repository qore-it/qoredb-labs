//! Frozen fixture, origin map, and the stored manifest of both stripes.

use crate::Frozen;
use crate::codes;
use crate::store::{
    BUNDLE_INNER, CATALOG_SOURCE, DIRECTORY_SOURCE, RECORD_BYTES, RECORD_SOURCE, RECORDS, Result,
    Shape, Stripe, position,
};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge::{self, ENTRY, VIEWS};
use qoredb_goals::edge_space::{GUARD, WINDOW};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

pub struct Fixture {
    pub bundle_inner: Vec<Vec<u8>>,
    pub bundle_record_sha256: Vec<String>,
    pub bundle_guard_sha256: Vec<String>,
    pub bundle_inner_sha256: Vec<String>,
    pub bundle_bytes: usize,
    pub bundle_file_sha256: String,
    pub directory: Vec<u8>,
    pub directory_file_sha256: String,
    pub catalog: Vec<u8>,
    pub catalog_file_sha256: String,
}

pub fn fixture(data: &Path) -> Result<Fixture> {
    let raw = fs::read(data.join(RECORD_SOURCE))?;
    if raw.len() != RECORDS * RECORD_BYTES {
        return Err(format!(
            "bundle is {} bytes, not {RECORDS}x{RECORD_BYTES}",
            raw.len()
        )
        .into());
    }
    let mut bundle_inner = Vec::with_capacity(RECORDS);
    let mut bundle_record_sha256 = Vec::with_capacity(RECORDS);
    let mut bundle_guard_sha256 = Vec::with_capacity(RECORDS);
    let mut bundle_inner_sha256 = Vec::with_capacity(RECORDS);
    for index in 0..RECORDS {
        let bytes = &raw[index * RECORD_BYTES..(index + 1) * RECORD_BYTES];
        let inner =
            edge::strip(index, bytes).map_err(|error| format!("record {index}: {error}"))?;
        if inner.len() != BUNDLE_INNER {
            return Err(format!("record {index} strips to {} bytes", inner.len()).into());
        }
        bundle_record_sha256.push(sha256_hex(bytes));
        bundle_guard_sha256.push(sha256_hex(&bytes[..GUARD]));
        bundle_inner_sha256.push(sha256_hex(inner));
        bundle_inner.push(inner.to_vec());
    }
    let directory = fs::read(data.join(DIRECTORY_SOURCE))?;
    if directory.len() != WINDOW {
        return Err(format!("directory is {} bytes", directory.len()).into());
    }
    let catalog = fs::read(data.join(CATALOG_SOURCE))?;
    if catalog.len() != VIEWS * ENTRY {
        return Err(format!("catalog is {} bytes", catalog.len()).into());
    }
    Ok(Fixture {
        bundle_bytes: raw.len(),
        bundle_file_sha256: sha256_hex(&raw),
        directory_file_sha256: sha256_hex(&directory),
        catalog_file_sha256: sha256_hex(&catalog),
        bundle_inner,
        bundle_record_sha256,
        bundle_guard_sha256,
        bundle_inner_sha256,
        directory,
        catalog,
    })
}

impl Fixture {
    pub fn report(&self) -> serde_json::Value {
        serde_json::json!({
            "bundle": {"source": RECORD_SOURCE, "file_bytes": self.bundle_bytes,
                "file_sha256": self.bundle_file_sha256, "records": RECORDS,
                "record_bytes": RECORD_BYTES, "guard_bytes": GUARD,
                "inner_bytes": BUNDLE_INNER,
                "record_sha256": self.bundle_record_sha256,
                "guard_sha256": self.bundle_guard_sha256,
                "inner_sha256": self.bundle_inner_sha256},
            "directory": {"source": DIRECTORY_SOURCE, "bytes": WINDOW,
                "sha256": self.directory_file_sha256},
            "catalog": {"source": CATALOG_SOURCE, "bytes": self.catalog.len(),
                "sha256": self.catalog_file_sha256}
        })
    }
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub schema: String,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub cost_sha256: String,
    pub stripes: BTreeMap<String, StripeStamp>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct StripeStamp {
    pub inner: usize,
    pub physical: usize,
    pub data_slots: usize,
    pub parity_slots: usize,
    pub origins: usize,
    pub background_sha256: String,
    pub payload_sha256: Vec<Vec<String>>,
    pub guard_sha256: Vec<Vec<String>>,
    pub origin: Vec<Origin>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
pub struct Origin {
    pub slot: usize,
    pub node: usize,
    pub row: usize,
    pub source: String,
    pub offset: usize,
    pub record_sha256: String,
    pub guard_sha256: String,
    pub payload_sha256: String,
}

fn origin_rows(shape: Shape, fixture: &Fixture) -> Vec<Origin> {
    (0..shape.origins)
        .map(|slot| {
            let (record, guard, payload, offset) = if shape.origins == RECORDS {
                (
                    fixture.bundle_record_sha256[slot].clone(),
                    fixture.bundle_guard_sha256[slot].clone(),
                    fixture.bundle_inner_sha256[slot].clone(),
                    slot * RECORD_BYTES,
                )
            } else {
                (
                    String::new(),
                    String::new(),
                    fixture.directory_file_sha256.clone(),
                    0,
                )
            };
            Origin {
                slot,
                node: slot / codes::ROWS,
                row: slot % codes::ROWS,
                source: shape.source.to_string(),
                offset,
                record_sha256: record,
                guard_sha256: guard,
                payload_sha256: payload,
            }
        })
        .collect()
}

impl Manifest {
    pub fn new(probe: &Frozen, stripes: &[Stripe; 2], fixture: &Fixture) -> Result<Manifest> {
        let mut map = BTreeMap::new();
        for stripe in stripes {
            let shape = stripe.shape;
            let payload_sha256 = stripe
                .payload
                .iter()
                .map(|rows| rows.iter().map(|packet| sha256_hex(packet)).collect())
                .collect();
            let guard_sha256 = (0..codes::NODES)
                .map(|node| {
                    (0..codes::ROWS)
                        .map(|row| {
                            sha256_hex(&edge::guard(
                                position(shape, node, row),
                                stripe.symbol(node, row),
                            ))
                        })
                        .collect()
                })
                .collect();
            map.insert(
                shape.name.to_string(),
                StripeStamp {
                    inner: shape.inner,
                    physical: shape.physical(),
                    data_slots: codes::SLOTS,
                    parity_slots: codes::PARITY,
                    origins: shape.origins,
                    background_sha256: stripe.background_sha256.clone(),
                    payload_sha256,
                    guard_sha256,
                    origin: origin_rows(shape, fixture),
                },
            );
        }
        Ok(Manifest {
            schema: "qoredb-edge/repair-manifest/v1".into(),
            plan_sha256: probe.plan_sha256.clone(),
            protocol_sha256: probe.protocol_sha256.clone(),
            cost_sha256: probe.cost_sha256.clone(),
            stripes: map,
        })
    }

    pub fn check(&self, stripe: &str, node: usize, row: usize, payload: &[u8]) -> Result<()> {
        let stamp = self
            .stripes
            .get(stripe)
            .ok_or_else(|| format!("manifest has no {stripe} stripe"))?;
        if stamp.payload_sha256[node][row] != sha256_hex(payload) {
            return Err(format!("{stripe} {node}/{row} fails its manifest checksum").into());
        }
        Ok(())
    }
}

pub fn report(stripe: &Stripe, fixture: &Fixture, shape: Shape) -> serde_json::Value {
    let payload_sha256: Vec<Vec<String>> = stripe
        .payload
        .iter()
        .map(|rows| rows.iter().map(|packet| sha256_hex(packet)).collect())
        .collect();
    let guard_sha256: Vec<Vec<String>> = (0..codes::NODES)
        .map(|node| {
            (0..codes::ROWS)
                .map(|row| {
                    sha256_hex(&edge::guard(
                        position(shape, node, row),
                        stripe.symbol(node, row),
                    ))
                })
                .collect()
        })
        .collect();
    serde_json::json!({
        "inner": shape.inner,
        "physical": shape.physical(),
        "data_slots": codes::SLOTS,
        "parity_slots": codes::PARITY,
        "origins": shape.origins,
        "background_slots": codes::SLOTS - shape.origins,
        "background_sha256": stripe.background_sha256,
        "payload_sha256": payload_sha256,
        "guard_sha256": guard_sha256,
        "stored_bytes": codes::NODES * codes::ROWS * shape.physical(),
        "origin": origin_rows(shape, fixture)
    })
}
