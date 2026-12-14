//! View admission, replay coverage and full audit.

use qoredb::PageLimits;
use qoredb::handoff::branches::View;
use qoredb::quorum::{Answer, Leader, Network, Read};

use super::delivery::compare_delivery_slot;
use super::layout::{self, storage};
use super::{Mirror, SlotMeta};
use crate::{Result, checked};

const AUDIT_ROWS: usize = 64;

/// Requires the source to expose exactly this pinned view, including policy.
pub(super) fn admit(leader: &Leader<impl Network>, actor: u32, view: &View) -> Result<()> {
    let Answer::View(actual) =
        checked(leader.read(actor, Read::View(view.branch, Some(view.cut.clone()))))?
    else {
        return Err("source returned another answer for the view".into());
    };
    if actual != *view {
        return Err("view does not authenticate against the source".into());
    }
    Ok(())
}

/// Resolves a recorded view to its local cut after re-authenticating it.
pub(super) fn authorize(
    mirror: &Mirror,
    leader: &Leader<impl Network>,
    actor: u32,
    view: &View,
) -> Result<u64> {
    mirror.check_live()?;
    if actor != mirror.actor {
        return Err("foreign actor for this mirror".into());
    }
    if view.branch != mirror.branch {
        return Err("wrong branch".into());
    }
    if view.policy != mirror.views[mirror.current].view.policy {
        return Err("policy mismatch or revocation".into());
    }
    let record = &mirror.views[mirror.current];
    if view.cut.domain != record.view.cut.domain
        || view.cut.epoch != record.view.cut.epoch
        || view.cut.through > record.view.cut.through
        || view.cut.checkpoint > record.view.cut.checkpoint
    {
        return Err("view outside the selected coverage".into());
    }
    admit(leader, actor, view)?;
    if record.view == *view {
        Ok(record.local)
    } else {
        layout::source_cut(mirror, view.cut.through)
    }
}

fn expect_view(record: &super::ViewRecord, delivered: usize, slots: &[SlotMeta]) -> Result<()> {
    let expected = if delivered == 0 {
        0
    } else {
        slots
            .get(delivered - 1)
            .ok_or("recorded view has no stored slot")?
            .local
    };
    if record.local != expected {
        return Err("recorded view does not map to its chronological slots".into());
    }
    Ok(())
}

/// Full source comparison: every stored delivery, view boundary, key and
/// branch must agree with a fresh authorized replay.
pub(super) fn coverage(mirror: &Mirror, leader: &Leader<impl Network>) -> Result<()> {
    mirror.check_live()?;
    let view = mirror.view().clone();
    admit(leader, mirror.actor, &view)?;
    let mut prior: Option<&super::ViewRecord> = None;
    for record in &mirror.views {
        if record.view.branch != mirror.branch {
            return Err("foreign sealed branch".into());
        }
        admit(leader, mirror.actor, &record.view)?;
        if let Some(previous) = prior
            && (record.view.cut.through < previous.view.cut.through
                || record.view.cut.checkpoint < previous.view.cut.checkpoint
                || record.local < previous.local
                || record.view.branch != previous.view.branch
                || record.view.policy != previous.view.policy
                || record.view.cut.domain != previous.view.cut.domain
                || record.view.cut.epoch != previous.view.cut.epoch)
        {
            return Err("recorded views are not monotonic".into());
        }
        prior = Some(record);
    }
    let covered = mirror.views[mirror.current].local;
    let mut slots = Vec::new();
    let mut after = 0;
    let cut = layout::local_cut(mirror, covered)?;
    while after < covered {
        let txs = storage(mirror.store.feed(cut, after, PageLimits::default()))?;
        if txs.items.is_empty() {
            return Err("incomplete projection frames".into());
        }
        for tx in txs.items {
            let local = after + 1;
            if tx.sequence != local || tx.request_id != format!("mirror/{local}") {
                return Err("unexpected transaction in projection".into());
            }
            let slot = layout::read_slot(mirror, 'b', local)?.ok_or("missing local slot")?;
            if slot.local != local || slot.unit != 0 {
                return Err("bad slot coordinate".into());
            }
            if slot.docs.is_empty() {
                let allowed = [
                    layout::ROOT.into(),
                    layout::keys_entity(mirror.branch),
                    layout::meta_entity('b', mirror.branch, local),
                    layout::meta_entity('a', mirror.branch, local),
                ];
                if tx.events.len() != allowed.len()
                    || tx.events.iter().map(|d| &d.entity).ne(allowed.iter())
                {
                    return Err("nonmetadata mutation outside a delivery".into());
                }
            } else {
                if tx.events.len() != slot.docs.len() + 3
                    || tx.events[0].entity != layout::meta_entity('b', mirror.branch, local)
                    || tx.events[1].entity != layout::meta_entity('a', mirror.branch, local)
                    || tx
                        .events
                        .last()
                        .is_none_or(|v| v.entity != layout::POSITION)
                {
                    return Err("uncovered mutation in delivery".into());
                }
                for (j, d) in slot.docs.iter().enumerate() {
                    let v = &tx.events[j + 2];
                    let doc: qoredb::handoff::branches::Document =
                        layout::parse(layout::payload(v)?)?;
                    if usize::from(d.ordinal) != j + 2
                        || v.event_time != Some(doc.time)
                        || v.entity != layout::key_entity(mirror.format, slot.branch, d.key)
                    {
                        return Err("divergent temporal locator".into());
                    }
                }
                slots.push(slot);
            }
            after = local;
        }
    }
    if slots.len() as u64 != mirror.deliveries {
        return Err("stored delivery count differs from the recorded view".into());
    }
    let mut cursor = None;
    let mut view_index = 0usize;
    let mut delivered = 0usize;
    let mut members = 0u64;
    let mut keys = std::collections::BTreeSet::new();
    let mut branches = std::collections::BTreeSet::new();
    loop {
        let Answer::Feed(page) =
            checked(leader.read(mirror.actor, Read::Feed(view.clone(), cursor.take(), 64)))?
        else {
            return Err("source returned another answer for the feed".into());
        };
        for delivery in &page.items {
            while view_index <= mirror.current
                && delivery.position > mirror.views[view_index].view.cut.through
            {
                expect_view(&mirror.views[view_index], delivered, &slots)?;
                view_index += 1;
            }
            let slot = slots
                .get(delivered)
                .ok_or("stored coverage has fewer deliveries than the source")?;
            compare_delivery_slot(mirror, slot.local, delivery)?;
            members += delivery.changes.len() as u64;
            if layout::source_cut(mirror, delivery.position)? != slot.local {
                return Err("missing delivery in recorded-cut index".into());
            }
            for doc in &delivery.changes {
                keys.insert(doc.key);
            }
            branches.insert(delivery.branch);
            delivered += 1;
        }
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    while view_index <= mirror.current {
        expect_view(&mirror.views[view_index], delivered, &slots)?;
        view_index += 1;
    }
    if delivered != slots.len() {
        return Err("source feed and stored coverage differ".into());
    }
    if keys != mirror.keys {
        return Err("stored key directory differs from the source feed".into());
    }
    if branches != mirror.branches {
        return Err("stored branch set differs from the source feed".into());
    }
    let docs = mirror.counters.verify_docs.get();
    mirror
        .counters
        .verify_docs
        .set(docs.saturating_add(members));
    Ok(())
}

/// Audits every committed local position, including seals and metadata.
pub(super) fn audit(mirror: &Mirror) -> Result<u64> {
    let last = layout::head(mirror)?;
    let cut = layout::local_cut(mirror, last)?;
    let mut after = 0u64;
    let mut audited = 0u64;
    let limits = PageLimits {
        rows: AUDIT_ROWS,
        bytes: 8 * 1024 * 1024,
        examined: 512,
    };
    while after < last {
        let page = storage(mirror.store.audit_page(cut, after, limits))?;
        if page.transactions == 0 {
            return Err("audit page made no progress".into());
        }
        after = page.next.unwrap_or(last);
        audited += page.transactions as u64;
    }
    let total = mirror.counters.audited.get();
    mirror.counters.audited.set(total.saturating_add(audited));
    Ok(audited)
}

pub(super) fn verify(mirror: &Mirror, leader: &Leader<impl Network>) -> Result<()> {
    coverage(mirror, leader)?;
    audit(mirror)?;
    Ok(())
}
