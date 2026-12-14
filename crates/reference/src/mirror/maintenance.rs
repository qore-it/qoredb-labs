//! Atomic current seal and bounded automatic maintenance.

use qoredb::handoff::branches::View;
use qoredb::{CompressionPolicy, PageLimits};

use super::layout::{self, ROOT, head, keys_entity, local_cut, meta_entity, row, storage};
use super::{Mirror, RootState, SlotMeta, ViewRecord};
use crate::Result;

const AUDIT_ROWS: usize = 4;

/// A window already packed by an interrupted attempt is completed work, not a
/// failure: only the seal pointer was lost.
fn pack(mirror: &mut Mirror, first: u64, last: u64, unit: qoredb::two_unit::Unit) -> Result<bool> {
    match qoredb::two_unit::seal(&mut mirror.store, first, last, unit) {
        Ok(packed) => Ok(packed),
        Err(qoredb::Error::Invalid("requested pack overlaps a published pack")) => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

/// Publishes a complete view pointer atomically with its key directory and a
/// metadata row in each unit.
pub(super) fn seal(
    mirror: &mut Mirror,
    target: &View,
    last_local: u64,
    new_deliveries: u64,
    policy: &dyn CompressionPolicy,
) -> Result<()> {
    let next_views = vec![ViewRecord {
        view: target.clone(),
        local: last_local,
    }];
    let current = 0;
    let deliveries = mirror
        .deliveries
        .checked_add(new_deliveries)
        .ok_or("delivery counter overflow")?;
    let root = RootState {
        version: super::FORMAT_VERSION,
        format: mirror.format,
        branch: mirror.branch,
        actor: mirror.actor,
        views: next_views.clone(),
        current,
        deliveries,
        pack_cursor: mirror.pack_cursor,
        move_cursor: mirror.move_cursor,
        audit_cursor: mirror.audit_cursor,
        packs: mirror.counters.packs.get(),
        moves: mirror.counters.moves.get(),
        audited: mirror.counters.audited.get(),
        writes: mirror.counters.writes.get().saturating_add(1),
    };
    let keys: Vec<u8> = mirror.keys.iter().copied().collect();
    let local = head(mirror)?.checked_add(1).ok_or("mirror exhausted")?;
    let slot = |unit: u8| SlotMeta {
        local,
        unit,
        position: target.cut.through,
        branch: mirror.branch,
        request: 0,
        docs: Vec::new(),
    };
    let mutations = vec![
        row(ROOT.into(), &root)?,
        row(keys_entity(mirror.branch), &keys)?,
        row(meta_entity('b', mirror.branch, local), &slot(0))?,
        row(meta_entity('a', mirror.branch, local), &slot(1))?,
    ];
    layout::commit(mirror, local, mutations, policy)?;
    mirror.views = next_views;
    mirror.current = current;
    mirror.deliveries = deliveries;
    Ok(())
}

/// Bounded automatic maintenance: one pack window, one relocation and one
/// audited page per catch-up. All soundness decisions stay with the store.
pub(super) fn maintain(mirror: &mut Mirror) -> Result<()> {
    let last = head(mirror)?;
    if last >= 3 {
        let first = mirror.pack_cursor.max(1);
        let end = (first + 7).min(last - 1);
        if end > first {
            let unit = if mirror.counters.packs.get().is_multiple_of(2) {
                qoredb::two_unit::Unit::Even
            } else {
                qoredb::two_unit::Unit::Odd
            };
            if pack(mirror, first, end, unit)? {
                let packs = mirror.counters.packs.get();
                mirror.counters.packs.set(packs + 1);
            }
            mirror.pack_cursor = end + 1;
        }
    }
    let cursor = mirror.move_cursor.max(1);
    if cursor < last {
        let unit = if mirror.counters.moves.get().is_multiple_of(2) {
            qoredb::two_unit::Unit::Odd
        } else {
            qoredb::two_unit::Unit::Even
        };
        if storage(qoredb::two_unit::relocate(&mut mirror.store, cursor, unit))? {
            let moves = mirror.counters.moves.get();
            mirror.counters.moves.set(moves + 1);
        }
        mirror.move_cursor = cursor + 1;
    }
    if mirror.audit_cursor < last {
        let cut = local_cut(mirror, last)?;
        let limits = PageLimits {
            rows: AUDIT_ROWS,
            bytes: 8 * 1024 * 1024,
            examined: 64,
        };
        let page = storage(mirror.store.audit_page(cut, mirror.audit_cursor, limits))?;
        if page.transactions == 0 {
            return Err("mirror audit page made no progress".into());
        }
        mirror.audit_cursor = page.next.unwrap_or(last);
        let audited = mirror.counters.audited.get();
        mirror
            .counters
            .audited
            .set(audited + page.transactions as u64);
    }
    Ok(())
}
