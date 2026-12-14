//! Stored manifest binding both coded stripes, the input origins and the anchor.

use crate::Frozen;
use crate::codes;
use crate::inputs::{self, Fixture};
use crate::store::{self, Stripe};
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::edge;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const SCHEMA: &str = "qoredb-select/repair-manifest/v1";

#[derive(Serialize, Deserialize, PartialEq, Eq)]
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

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct StripeStamp {
    pub inner: usize,
    pub physical: usize,
    pub origins: usize,
    pub padding_slots: usize,
    pub padding_sha256: String,
    pub stored_bytes: usize,
    pub payload_sha256: Vec<Vec<String>>,
    pub guard_sha256: Vec<Vec<String>>,
    pub origin: Vec<Origin>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub schema: String,
    pub plan_sha256: String,
    pub protocol_sha256: String,
    pub cost_sha256: String,
    pub anchor_sha256: String,
    pub root_sha256: String,
    pub stripes: BTreeMap<String, StripeStamp>,
}

pub fn root_sha256(anchor_sha256: &str, stripes: &[Stripe; 2]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"qoredb-select-024/manifest-root/v1");
    hasher.update((anchor_sha256.len() as u64).to_le_bytes());
    hasher.update(anchor_sha256.as_bytes());
    for stripe in stripes {
        hasher.update(stripe.shape.name.as_bytes());
        hasher.update((stripe.shape.inner as u64).to_le_bytes());
        hasher.update((stripe.origins as u64).to_le_bytes());
        hasher.update((stripe.padding_slots as u64).to_le_bytes());
        hasher.update(stripe.padding_sha256.as_bytes());
        for packet in stripe.payload.iter().flatten() {
            hasher.update(sha256_hex(packet).as_bytes());
        }
    }
    store::hex(hasher.finalize().as_slice())
}

fn origins(stripe: &Stripe, fixture: &Fixture) -> Vec<Origin> {
    (0..stripe.origins)
        .map(|slot| {
            let (node, row) = (slot / codes::ROWS, slot % codes::ROWS);
            if stripe.shape.name == store::DATA.name {
                Origin {
                    slot,
                    node,
                    row,
                    source: inputs::DATA_SOURCE.to_string(),
                    offset: inputs::physical(slot) * inputs::RECORD_BYTES,
                    record_sha256: fixture.data_record_sha256[slot].clone(),
                    guard_sha256: fixture.data_guard_sha256[slot].clone(),
                    payload_sha256: fixture.data_inner_sha256[slot].clone(),
                }
            } else {
                let (source, offset) = fixture.aux_source[slot];
                Origin {
                    slot,
                    node,
                    row,
                    source: source.to_string(),
                    offset,
                    record_sha256: String::new(),
                    guard_sha256: String::new(),
                    payload_sha256: sha256_hex(&fixture.aux[slot]),
                }
            }
        })
        .collect()
}

impl Manifest {
    pub fn new(
        frozen: &Frozen,
        stripes: &[Stripe; 2],
        fixture: &Fixture,
    ) -> crate::Result<Manifest> {
        let mut map = BTreeMap::new();
        for stripe in stripes {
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
                                store::position(node, row),
                                stripe.symbol(node, row),
                            ))
                        })
                        .collect()
                })
                .collect();
            map.insert(
                stripe.shape.name.to_string(),
                StripeStamp {
                    inner: stripe.shape.inner,
                    physical: stripe.shape.physical(),
                    origins: stripe.origins,
                    padding_slots: stripe.padding_slots,
                    padding_sha256: stripe.padding_sha256.clone(),
                    stored_bytes: codes::NODES * codes::ROWS * stripe.shape.physical(),
                    payload_sha256,
                    guard_sha256,
                    origin: origins(stripe, fixture),
                },
            );
        }
        Ok(Manifest {
            schema: SCHEMA.to_string(),
            plan_sha256: frozen.plan_sha256.clone(),
            protocol_sha256: frozen.protocol_sha256.clone(),
            cost_sha256: frozen.cost_sha256.clone(),
            anchor_sha256: fixture.anchor_sha256.clone(),
            root_sha256: root_sha256(&fixture.anchor_sha256, stripes),
            stripes: map,
        })
    }

    pub fn check(
        &self,
        stripe: &str,
        node: usize,
        row: usize,
        payload: &[u8],
    ) -> crate::Result<()> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Shape;

    fn shape(name: &'static str) -> Shape {
        Shape {
            name,
            inner: 8,
            source: "test",
        }
    }

    fn stripe(name: &'static str) -> Stripe {
        store::build(shape(name), &[vec![1u8; 8], vec![2u8; 8]]).unwrap()
    }

    #[test]
    fn the_root_binds_the_anchor_and_both_stripes() {
        let stripes = [stripe("one"), stripe("two")];
        let first = root_sha256("aa", &stripes);
        assert_eq!(first, root_sha256("aa", &stripes));
        assert_ne!(first, root_sha256("bb", &stripes));
        let other = [stripe("one"), stripe("three")];
        assert_ne!(first, root_sha256("aa", &other));
    }
}
