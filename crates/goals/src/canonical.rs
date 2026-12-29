//! Deterministic serialization and SHA-256 byte digests.
//!
//! A digest here binds one particular serialized byte string. It is not a
//! signature, an attestation, or evidence that a person or runner reviewed the
//! content. `serde_json` preserves struct field order and `BTreeMap` keys are
//! sorted, so re-serializing a parsed value reproduces the same bytes.

use serde::Serialize;
use sha2::{Digest, Sha256};

/// Serialize to compact JSON. Callers use this as the canonical byte form.
pub fn canonical_json<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}

/// SHA-256 of arbitrary bytes as lowercase hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    finish_sha256(hasher)
}

pub(crate) fn finish_sha256(hasher: Sha256) -> String {
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest.as_slice() {
        use std::fmt::Write as _;
        write!(out, "{byte:02x}").expect("writing to String cannot fail");
    }
    out
}

pub fn is_sha256(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// SHA-256 of the value's canonical JSON.
pub fn digest_of<T: Serialize>(value: &T) -> Result<String, serde_json::Error> {
    let json = canonical_json(value)?;
    Ok(sha256_hex(json.as_bytes()))
}

/// Digest used to bind a runner-produced label to its run and case.
#[derive(Serialize)]
struct LabelPayload<'a> {
    run_id: &'a str,
    case_digest: &'a str,
    label: &'a str,
}

/// The label digest a runner stores beside its label. Anyone can recompute it,
/// which is the point: it detects accidental drift and incomplete edits, not a
/// malicious runner that fabricates all three inputs.
pub fn label_digest(
    run_id: &str,
    case_digest: &str,
    label: &str,
) -> Result<String, serde_json::Error> {
    digest_of(&LabelPayload {
        run_id,
        case_digest,
        label,
    })
}
