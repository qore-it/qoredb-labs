//! Cursor/store reconciliation and exact acknowledged-receipt identity.

use qoredb::{Cut, Operation, PageLimits, Store, StoreInfo, Transaction, VersionId};
use sha2::{Digest, Sha256};

use crate::import::Stop;
use crate::import::cursor::Cursor;
use crate::import::manifest::{Manifest, encode_hex};

use super::store_error;

pub(crate) fn validate_cursor(
    cursor: &Cursor,
    manifest: &Manifest,
    info: &StoreInfo,
    store: &Store,
) -> std::result::Result<(), Stop> {
    cursor.validate_shape()?;
    if cursor.manifest_sha256 != manifest.raw_sha256 || cursor.manifest_bytes != manifest.raw_bytes
    {
        return Err(Stop::new(
            "manifest_changed",
            "the manifest bytes differ from the cursor's durable fingerprint",
        ));
    }
    if cursor.namespace != manifest.namespace {
        return Err(Stop::new(
            "cursor_manifest_mismatch",
            "cursor namespace differs from the manifest",
        ));
    }
    if cursor.chunk_count != manifest.chunks.len() as u64 {
        return Err(Stop::new(
            "cursor_manifest_mismatch",
            "cursor chunk count differs from the manifest",
        ));
    }
    if cursor.store_id != info.store_id.to_string() {
        return Err(Stop::new(
            "cursor_store_mismatch",
            "cursor belongs to a different store",
        ));
    }
    if cursor.ack_head > info.head || cursor.ack_events > info.events {
        return Err(Stop::new(
            "cursor_ahead_of_store",
            "cursor acknowledges a prefix the store does not have",
        ));
    }
    if cursor.ack_head == info.head && cursor.ack_events != info.events {
        return Err(Stop::new(
            "cursor_store_prefix_mismatch",
            "cursor event count does not match the store at the acknowledged head",
        ));
    }
    if cursor.ack_head > 0 {
        let (request_id, digest) =
            last_receipt_at(store, info, cursor.ack_head)?.ok_or_else(|| {
                Stop::new(
                    "cursor_last_receipt_mismatch",
                    "the store has no transaction at the cursor's acknowledged head",
                )
            })?;
        if Some(request_id.as_str()) != cursor.last_request_id.as_deref()
            || Some(digest.as_str()) != cursor.last_receipt_digest.as_deref()
        {
            return Err(Stop::new(
                "cursor_last_receipt_mismatch",
                "the transaction at the cursor's acknowledged head is not the acknowledged receipt",
            ));
        }
    }
    if cursor.status == "in_progress" {
        let chunk = &manifest.chunks[cursor.chunk_index as usize];
        if cursor.byte_offset > chunk.bytes {
            return Err(Stop::new(
                "cursor_offset_beyond_chunk",
                "cursor byte offset is beyond the active chunk",
            ));
        }
    }
    Ok(())
}

pub(crate) fn last_receipt_at(
    store: &Store,
    info: &StoreInfo,
    sequence: u64,
) -> std::result::Result<Option<(String, String)>, Stop> {
    if sequence == 0 {
        return Ok(None);
    }
    let cut = Cut {
        store_id: info.store_id,
        sequence,
    };
    let page = store
        .feed(
            cut,
            sequence - 1,
            PageLimits {
                rows: 1,
                bytes: 32 * 1024 * 1024,
                examined: 1,
            },
        )
        .map_err(store_error)?;
    let transaction = page.items.first().ok_or_else(|| {
        Stop::new(
            "store_prefix_mismatch",
            "the store has no transaction at the acknowledged head",
        )
    })?;
    if transaction.sequence != sequence {
        return Err(Stop::new(
            "store_prefix_mismatch",
            "the store transaction does not match the acknowledged head",
        ));
    }
    Ok(Some((
        transaction.request_id.clone(),
        receipt_digest(transaction),
    )))
}

/// Importer receipt identity for the transaction the engine feed decoded at a
/// pinned sequence. It is not an engine-internal request digest, but it binds
/// the cursor to the exact visible transaction content at that sequence.
fn receipt_digest(transaction: &Transaction) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"qoredb/import/receipt/v1\0");
    hasher.update(transaction.store_id.0);
    hasher.update(transaction.sequence.to_be_bytes());
    hash_bytes(&mut hasher, transaction.request_id.as_bytes());
    hasher.update((transaction.events.len() as u64).to_be_bytes());
    for event in &transaction.events {
        hasher.update(event.id.transaction.to_be_bytes());
        hasher.update(event.id.ordinal.to_be_bytes());
        hash_bytes(&mut hasher, event.entity.as_bytes());
        match event.event_time {
            Some(time) => {
                hasher.update([1u8]);
                hasher.update(time.to_be_bytes());
            }
            None => hasher.update([0u8]),
        }
        hash_version_id(&mut hasher, event.predecessor);
        hash_version_id(&mut hasher, event.prior_live);
        match &event.operation {
            Operation::Put { payload } => {
                hasher.update([1u8]);
                hash_bytes(&mut hasher, payload.as_bytes());
            }
            Operation::Delete { reason } => {
                hasher.update([2u8]);
                hash_bytes(&mut hasher, reason.as_bytes());
            }
            Operation::Restore { payload } => {
                hasher.update([3u8]);
                hash_bytes(&mut hasher, payload.as_bytes());
            }
        }
    }
    encode_hex(&hasher.finalize())
}

fn hash_bytes(hasher: &mut Sha256, bytes: &[u8]) {
    hasher.update((bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
}

fn hash_version_id(hasher: &mut Sha256, id: Option<VersionId>) {
    match id {
        Some(id) => {
            hasher.update([1u8]);
            hasher.update(id.transaction.to_be_bytes());
            hasher.update(id.ordinal.to_be_bytes());
        }
        None => hasher.update([0u8]),
    }
}
