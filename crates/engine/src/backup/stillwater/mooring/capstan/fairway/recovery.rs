use super::super::super::{Reply, compare_paged};
use super::{
    BAD, CACHE, LANE, Pair, Report, Result, Selection, Store, Value, ensure, json, restore,
    selection,
};
use super::{Overlay, Variant, basin::Window};
use crate::{PageLimits, StoreInfo, SubscriptionStatus};
use std::{path::Path, time::Instant};

pub(super) fn rebuild(
    dir: &Path,
    base: &Report,
    count: u64,
    row: &mut Value,
    variant: Variant,
) -> Result<Store> {
    let start = Instant::now();
    let original;
    let window = (variant != Variant::Fairway)
        .then(|| Window::recover(dir, variant == Variant::Twin))
        .transpose()?;
    let selected = match &window {
        Some(w) => &w.selected,
        None => {
            original = Selection::read(dir)?;
            &original
        }
    };
    let seal = selected.seal.as_ref().ok_or(BAD)?;
    ensure(
        selected.tip.n == count
            && selected.tip.base == base.sha256
            && seal.anchor.n == count / 2
            && seal.anchor.base == base.sha256,
        BAD,
    )?;
    let prefix = selection::reopen(dir, seal)?;
    let dest = dir.join("recovered");
    let copy = Instant::now();
    let restored = restore(&dir.join("replacement"), &dest, Default::default())?;
    ensure(restored == *base, BAD)?;
    row["recovery_copy_us"] = json!(copy.elapsed().as_micros());
    let apply = Instant::now();
    let (suffix, debt) = if let Some(window) = &window {
        let mut suffix = Overlay::open(dir)?;
        suffix.check_origin(&seal.anchor)?;
        let debt = window.apply(&mut suffix)?;
        (suffix, debt)
    } else {
        Pair::recover_from(dir, &base.sha256, &selected.tip, Some(&seal.anchor))?
    };
    ensure(debt == 2, BAD)?;
    row["replayed"] = json!(debt);
    row["prefix_rows"] = json!(prefix.materialize(&dest)?);
    row["suffix_rows"] = json!(suffix.materialize(&dest)?);
    row["suffix_bytes"] = json!(dir.join("overlay").metadata()?.len());
    row["materialize_us"] = json!(apply.elapsed().as_micros());
    let db = Store::open(&dest, CACHE)?;
    row["recovery_us"] = json!(start.elapsed().as_micros());
    Ok(db)
}

pub(super) fn reconcile(
    db: &mut Store,
    base: &Report,
    expected: StoreInfo,
    status: SubscriptionStatus,
    replies: &[Reply],
) -> Result<()> {
    ensure(
        db.info()? == expected && db.subscriber(LANE)?.status()? == status,
        BAD,
    )?;
    // Small fixtures also cross feed and audit page boundaries.
    let rows = if replies.len() < 256 { 2 } else { 256 };
    compare_paged(db, base.store, replies, rows)?;
    let cut = db.pin(None)?;
    let mut after = base.store.head;
    let mut events = base.store.events;
    let mut logical = base.store.logical_payload_bytes;
    while after < cut.sequence {
        let page = db.audit_page(
            cut,
            after,
            PageLimits {
                rows,
                ..Default::default()
            },
        )?;
        ensure(page.transactions > 0, BAD)?;
        after += page.transactions as u64;
        ensure(page.next.unwrap_or(cut.sequence) == after, BAD)?;
        events += page.events as u64;
        logical += page.logical_payload_bytes;
    }
    ensure(
        after == expected.head
            && events == expected.events
            && logical == expected.logical_payload_bytes,
        BAD,
    )
}
