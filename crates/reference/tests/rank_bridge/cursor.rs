use qoredb::{Cut, SearchScore, SearchSelector, VersionId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

use super::format::Refusal;

#[derive(Serialize, Deserialize)]
pub(super) struct CursorBody {
    pub cut: Cut,
    pub terms: Vec<String>,
    pub selector: SearchSelector,
    pub id: VersionId,
    pub score: SearchScore,
}

pub(super) fn token(body: &CursorBody) -> Result<String, Refusal> {
    let bytes = serde_json::to_vec(body).map_err(|_| Refusal::InvalidCursor)?;
    let mut hasher = Sha256::new();
    hasher.update(b"qoredb/rank-bridge/after/v1\0");
    hasher.update(&bytes);
    let mut token = format!(
        "r1.{}.{}.{}.",
        body.cut.sequence, body.id.transaction, body.id.ordinal
    );
    for byte in hasher.finalize() {
        write!(token, "{byte:02x}").expect("writing to String cannot fail");
    }
    Ok(token)
}

pub(super) fn parts(token: &str) -> Result<(u64, VersionId), Refusal> {
    if token.len() > 128 {
        return Err(Refusal::InvalidCursor);
    }
    let mut parts = token.split('.');
    if parts.next() != Some("r1") {
        return Err(Refusal::InvalidCursor);
    }
    let sequence = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let transaction = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let ordinal = parts
        .next()
        .and_then(|part| part.parse().ok())
        .ok_or(Refusal::InvalidCursor)?;
    let digest = parts.next().ok_or(Refusal::InvalidCursor)?;
    if parts.next().is_some()
        || digest.len() != 64
        || !digest.bytes().all(|byte| byte.is_ascii_hexdigit())
        || transaction == 0
        || transaction > sequence
    {
        return Err(Refusal::InvalidCursor);
    }
    Ok((
        sequence,
        VersionId {
            transaction,
            ordinal,
        },
    ))
}
