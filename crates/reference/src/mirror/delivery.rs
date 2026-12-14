//! One delivery per local position, preserving source identities.

use qoredb::handoff::branches::{Delivery, Document, Edit};
use qoredb::{CompressionPolicy, Operation, Selector, VersionId};

use super::layout::{
    self, MAX_MUTATIONS, encode, head, key_entity, local_cut, meta_entity, read_slot, row, storage,
};
use super::{DocRef, MARKER, Mirror, SlotMeta};
use crate::Result;

/// Appends one delivery as its own local position. Both units receive a
/// metadata row so every slot has a fragment in each unit.
pub(super) fn store_delivery(
    mirror: &mut Mirror,
    delivery: &Delivery,
    policy: &dyn CompressionPolicy,
) -> Result<u64> {
    let local = head(mirror)?.checked_add(1).ok_or("mirror exhausted")?;
    if delivery.changes.is_empty() {
        return Err("source delivery contains no documents".into());
    }
    if delivery.changes.len() + 3 > MAX_MUTATIONS {
        return Err("source delivery exceeds mirror mutation budget".into());
    }
    let mut docs = Vec::with_capacity(delivery.changes.len());
    let mut mutations = Vec::with_capacity(delivery.changes.len() + 3);
    for (index, doc) in delivery.changes.iter().enumerate() {
        check_document(delivery, doc, index)?;
        mirror.keys.insert(doc.key);
        mirror.branches.insert(delivery.branch);
        docs.push(DocRef {
            key: doc.key,
            ordinal: u16::try_from(index + 2).map_err(|_| "document ordinal overflow")?,
        });
        mutations.push(qoredb::Mutation {
            entity: key_entity(mirror.format, delivery.branch, doc.key),
            event_time: Some(doc.time),
            operation: Operation::Put {
                payload: encode(doc)?,
            },
        });
    }
    let meta = SlotMeta {
        local,
        unit: 0,
        position: delivery.position,
        branch: delivery.branch,
        request: delivery.request,
        docs: docs.clone(),
    };
    mutations.insert(0, row(meta_entity('b', mirror.branch, local), &meta)?);
    mutations.insert(
        1,
        row(
            meta_entity('a', mirror.branch, local),
            &SlotMeta { unit: 1, ..meta },
        )?,
    );
    let mut mapping = row(layout::POSITION.into(), &(delivery.position, local))?;
    mapping.event_time = Some(layout::source_time(delivery.position));
    mutations.push(mapping);
    layout::commit(mirror, local, mutations, policy)?;
    let stored = mirror.counters.docs.get();
    mirror
        .counters
        .docs
        .set(stored + delivery.changes.len() as u64);
    let redacted = delivery
        .changes
        .iter()
        .filter(|doc| matches!(doc.edit, Edit::Denied | Edit::Erased))
        .count() as u64;
    let current = mirror.counters.redacted.get();
    mirror.counters.redacted.set(current + redacted);
    Ok(local)
}

pub(super) fn check_document(delivery: &Delivery, doc: &Document, index: usize) -> Result<()> {
    if doc.key == MARKER {
        return Err("source delivery contains the reserved marker key".into());
    }
    if doc.id.transaction != delivery.position || usize::from(doc.id.ordinal) != index {
        return Err("document identity does not match its delivery position".into());
    }
    if doc
        .previous
        .is_some_and(|previous| previous.transaction >= doc.id.transaction)
    {
        return Err("document predecessor is not older than its version".into());
    }
    Ok(())
}

pub(super) fn read_doc_exact(
    mirror: &Mirror,
    local: u64,
    branch: u32,
    key: u8,
    ordinal: u16,
) -> Result<Document> {
    let cut = local_cut(mirror, head(mirror)?)?;
    let entity = key_entity(mirror.format, branch, key);
    let id = VersionId {
        transaction: local,
        ordinal,
    };
    let version = storage(mirror.store.point(cut, &entity, Selector::Exact(id)))?
        .ok_or("mirrored document is missing")?;
    layout::parse(layout::payload(&version)?)
}

/// Compares a stored slot with a fresh delivery, including every document.
pub(super) fn compare_delivery_slot(
    mirror: &Mirror,
    local: u64,
    delivery: &Delivery,
) -> Result<()> {
    let even = read_slot(mirror, 'b', local)?.ok_or("stored slot metadata is missing")?;
    let odd = read_slot(mirror, 'a', local)?.ok_or("stored slot metadata is missing")?;
    if even.unit != 0
        || odd.unit != 1
        || even.docs != odd.docs
        || even.local != odd.local
        || even.position != odd.position
        || even.branch != odd.branch
        || even.request != odd.request
    {
        return Err("stored slot units disagree".into());
    }
    if even.local != local
        || even.position != delivery.position
        || even.branch != delivery.branch
        || even.request != delivery.request
        || even.docs.len() != delivery.changes.len()
    {
        return Err("stored slot does not match the source delivery".into());
    }
    for (slot, doc) in even.docs.iter().zip(&delivery.changes) {
        if slot.key != doc.key {
            return Err("stored slot document order differs".into());
        }
        let stored = read_doc_exact(mirror, local, delivery.branch, doc.key, slot.ordinal)?;
        if stored != *doc {
            return Err("stored document differs from the source delivery".into());
        }
    }
    Ok(())
}

/// Nonempty delivery slots after the covered cut, from interrupted attempts.
pub(super) fn slots_after(mirror: &Mirror, covered: u64) -> Result<Vec<u64>> {
    let last = head(mirror)?;
    let mut slots = Vec::new();
    let mut local = covered.checked_add(1).ok_or("mirror exhausted")?;
    while local <= last {
        if let Some(meta) = read_slot(mirror, 'b', local)?
            && !meta.docs.is_empty()
        {
            slots.push(local);
        }
        local += 1;
    }
    Ok(slots)
}
