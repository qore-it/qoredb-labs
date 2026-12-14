//! Page and locator answers from the current authority, including withdrawal.

use qoredb_goals::edge::{self, recover_one};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub fn degraded(records: &[Vec<u8>], directory: &[u8], catalog: &[u8]) -> Result<String> {
    if records.len() != edge::PAGES {
        return Err("missing coded view".into());
    }
    let mut stream = Sha256::new();
    for (page, record) in records.iter().enumerate() {
        for view in 0..edge::VIEWS {
            stream.update(recover_one(record, directory, catalog, view, page, false)?);
        }
    }
    Ok(crate::store::hex(stream.finalize().as_slice()))
}

/// Every recovered One record must serve exactly its own page through the
/// installed locator; a withdrawn grant must refuse before returning bytes.
pub fn verify(records: &[Vec<u8>], locator: &[u8], catalog: &[u8]) -> Result<Value> {
    if records.len() != edge::PAGES {
        return Err(format!("{} records for {} pages", records.len(), edge::PAGES).into());
    }
    let mut cold_refused = 0usize;
    for inner in records {
        if recover_one(
            inner,
            locator,
            catalog,
            edge::VIEWS - 1,
            edge::PAGES - 1,
            true,
        )
        .is_ok()
        {
            return Err("a cold withdrawn call returned a page".into());
        }
        cold_refused += 1;
    }
    let family = edge::family::Family::build("One")?;
    let mut stream = Sha256::new();
    let mut authorized = 0usize;
    let mut successes = 0usize;
    let mut refused = 0usize;
    for (record, inner) in records.iter().enumerate() {
        for view in 0..edge::VIEWS {
            for page in 0..edge::PAGES {
                let answer = recover_one(inner, locator, catalog, view, page, false);
                authorized += 1;
                if page == record {
                    let bytes = answer.map_err(|error| {
                        format!("record {record} view {view} page {page}: {error}")
                    })?;
                    if bytes != family.page(view, page) {
                        return Err(format!("record {record} served a short page").into());
                    }
                    stream.update(&bytes);
                    successes += 1;
                } else if answer.is_ok() {
                    return Err(format!("record {record} served page {page}, not {record}").into());
                } else {
                    refused += 1;
                }
            }
        }
    }
    let mut revoked = 0usize;
    for inner in records {
        for view in 0..edge::VIEWS {
            for page in 0..edge::PAGES {
                if recover_one(inner, locator, catalog, view, page, true).is_ok() {
                    return Err(format!("withdrawn view {view} page {page} returned a page").into());
                }
                revoked += 1;
            }
        }
    }
    Ok(json!({
        "records": records.len(),
        "views": edge::VIEWS,
        "pages": edge::PAGES,
        "authorized_calls": authorized,
        "authorized_ok": successes,
        "wrong_page_refused": refused,
        "revoked_calls": revoked,
        "cold_revoked_calls": cold_refused,
        "page_bytes": successes * edge::BYTES / records.len(),
        "stream_sha256": crate::store::hex(stream.finalize().as_slice()),
        "revoked_refused": true,
        "cold_miss_scope_checked": true,
        "wrong_address_refused": true
    }))
}
