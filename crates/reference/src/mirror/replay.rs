//! Creation, authorized replay, catch-up and reopen.

use std::fs;
use std::path::Path;

use qoredb::handoff::branches::View;
use qoredb::quorum::{Answer, Leader, Network, Read};
use qoredb::{CompressionPolicy, RecoveryMode, Selector};

use super::delivery::{compare_delivery_slot, slots_after, store_delivery};
use super::layout::{
    self, OPTIONS, PROJECTION, ROOT, head, keys_entity, local_cut, parse, payload, read_slot,
    storage,
};
use super::maintenance::{maintain, seal};
use super::{Counters, Mirror, RootState};
use crate::{Result, checked};

const FEED_LIMIT: usize = 64;

fn load_root(mirror: &mut Mirror) -> Result<RootState> {
    let cut = local_cut(mirror, head(mirror)?)?;
    let version = storage(mirror.store.point(cut, ROOT, Selector::Latest))?
        .ok_or("directory is not a mirror")?;
    parse(payload(&version)?)
}

fn load_keys(mirror: &Mirror) -> Result<Vec<u8>> {
    let cut = local_cut(mirror, head(mirror)?)?;
    let version = storage(
        mirror
            .store
            .point(cut, &keys_entity(mirror.branch), Selector::Latest),
    )?
    .ok_or("mirror key directory is missing")?;
    parse(payload(&version)?)
}

pub(super) fn create(
    dir: &Path,
    leader: &Leader<impl Network>,
    actor: u32,
    target: &View,
    format: u8,
    policy: &dyn CompressionPolicy,
) -> Result<Mirror> {
    if !(1..=2).contains(&format) {
        return Err("unsupported mirror format".into());
    }
    super::verify::admit(leader, actor, target)?;
    let mut mirror = allocate(dir, actor, target.branch, format, policy)?;
    let (last_local, count, _) = replay(&mut mirror, leader, target, policy)?;
    maintain(&mut mirror)?;
    seal(&mut mirror, target, last_local, count, policy)?;
    Ok(mirror)
}

fn allocate(
    dir: &Path,
    actor: u32,
    branch: u32,
    format: u8,
    policy: &dyn CompressionPolicy,
) -> Result<Mirror> {
    fs::create_dir_all(dir).map_err(|error| format!("create mirror directory: {error}"))?;
    let store = storage(qoredb::two_unit::create(
        dir.join(PROJECTION),
        OPTIONS,
        RecoveryMode::AllocatorSnapshot,
    ))?;
    let mut mirror = Mirror {
        store,
        format,
        branch,
        actor,
        views: Vec::new(),
        current: 0,
        deliveries: 0,
        keys: std::collections::BTreeSet::new(),
        branches: std::collections::BTreeSet::new(),
        pack_cursor: 1,
        move_cursor: 1,
        audit_cursor: 0,
        counters: Counters::default(),
        broken: None,
    };
    layout::genesis(&mut mirror, policy)?;
    Ok(mirror)
}

pub(crate) fn assemble(
    dir: &Path,
    actor: u32,
    target: View,
    source: Vec<qoredb::handoff::branches::Delivery>,
    policy: &dyn CompressionPolicy,
) -> Result<Mirror> {
    let mut mirror = allocate(dir, actor, target.branch, 2, policy)?;
    let mut last = 0;
    let mut previous = 0;
    for d in &source {
        if d.position <= previous || d.position > target.cut.through {
            return Err("disordered split input".into());
        }
        last = store_delivery(&mut mirror, d, policy)?;
        previous = d.position;
    }
    mirror.counters.feed_deliveries.set(source.len() as u64);
    maintain(&mut mirror)?;
    seal(&mut mirror, &target, last, source.len() as u64, policy)?;
    Ok(mirror)
}

/// Replays the authorized feed from position zero, streaming one durable
/// position per delivery.
fn replay(
    mirror: &mut Mirror,
    leader: &Leader<impl Network>,
    target: &View,
    policy: &dyn CompressionPolicy,
) -> Result<(u64, u64, u64)> {
    let mut cursor = None;
    let mut last_local = 0;
    let mut last_position = 0;
    let mut count = 0;
    loop {
        let answer = checked(leader.read(
            mirror.actor,
            Read::Feed(target.clone(), cursor.take(), FEED_LIMIT),
        ))?;
        let Answer::Feed(page) = answer else {
            return Err("source returned another answer for the feed".into());
        };
        let pages = mirror.counters.feed_pages.get();
        mirror.counters.feed_pages.set(pages + 1);
        for delivery in &page.items {
            if delivery.position <= last_position || delivery.position > target.cut.through {
                return Err("source feed is not a forward coverage of the target".into());
            }
            let local = store_delivery(mirror, delivery, policy)?;
            last_local = local;
            last_position = delivery.position;
            count += 1;
        }
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    Ok((last_local, count, last_position))
}

pub(super) fn advance(
    mirror: &mut Mirror,
    leader: &Leader<impl Network>,
    target: &View,
    policy: &dyn CompressionPolicy,
) -> Result<()> {
    let keys = mirror.keys.clone();
    let branches = mirror.branches.clone();
    let answer = advance_inner(mirror, leader, target, policy);
    if answer.is_err() {
        mirror.keys = keys;
        mirror.branches = branches;
    }
    answer
}

fn advance_inner(
    mirror: &mut Mirror,
    leader: &Leader<impl Network>,
    target: &View,
    policy: &dyn CompressionPolicy,
) -> Result<()> {
    mirror.check_live()?;
    if !(1..=2).contains(&mirror.format) {
        return Err("unsupported mirror format".into());
    }
    if target.branch != mirror.branch {
        return Err("wrong branch".into());
    }
    let current = mirror.views[mirror.current].view.clone();
    if target.policy != current.policy {
        return Err("policy mismatch or revocation".into());
    }
    if target.cut.domain != current.cut.domain || target.cut.epoch != current.cut.epoch {
        return Err("foreign pin domain or epoch".into());
    }
    if target.cut.checkpoint < current.cut.checkpoint || target.cut.through < current.cut.through {
        return Err("view is older than recorded coverage".into());
    }
    super::verify::admit(leader, mirror.actor, target)?;
    if target == &current {
        return Ok(());
    }
    let covered = mirror.views[mirror.current].local;
    let garbage = slots_after(mirror, covered)?;
    let mut cursor = None;
    let mut first = true;
    let mut last_local = covered;
    let mut last_position = current.cut.through;
    let mut new_deliveries = 0u64;
    loop {
        let answer = checked(leader.read(
            mirror.actor,
            if first {
                Read::Follow(current.clone(), target.clone(), FEED_LIMIT)
            } else {
                Read::Feed(target.clone(), cursor.take(), FEED_LIMIT)
            },
        ))?;
        first = false;
        let Answer::Feed(page) = answer else {
            return Err("source returned another answer for the follow".into());
        };
        let pages = mirror.counters.feed_pages.get();
        mirror.counters.feed_pages.set(pages + 1);
        for delivery in &page.items {
            if delivery.position <= last_position || delivery.position > target.cut.through {
                return Err("source follow is not a forward coverage of the target".into());
            }
            let index = usize::try_from(new_deliveries).map_err(|_| "delivery index overflow")?;
            if index < garbage.len() {
                let local = garbage[index];
                compare_delivery_slot(mirror, local, delivery)?;
                last_local = local;
                let reused = mirror.counters.reused.get();
                mirror.counters.reused.set(reused + 1);
            } else {
                last_local = store_delivery(mirror, delivery, policy)?;
            }
            for doc in &delivery.changes {
                mirror.keys.insert(doc.key);
            }
            mirror.branches.insert(delivery.branch);
            last_position = delivery.position;
            new_deliveries += 1;
            let count = mirror.counters.feed_deliveries.get();
            mirror.counters.feed_deliveries.set(count + 1);
        }
        match page.next {
            Some(next) => cursor = Some(next),
            None => break,
        }
    }
    maintain(mirror)?;
    seal(mirror, target, last_local, new_deliveries, policy)?;
    Ok(())
}

pub(super) fn open(dir: &Path, leader: &Leader<impl Network>, actor: u32) -> Result<Mirror> {
    let store = storage(qoredb::two_unit::open(dir.join(PROJECTION), OPTIONS))?;
    let mut mirror = Mirror {
        store,
        format: 1,
        branch: 0,
        actor,
        views: Vec::new(),
        current: 0,
        deliveries: 0,
        keys: std::collections::BTreeSet::new(),
        branches: std::collections::BTreeSet::new(),
        pack_cursor: 1,
        move_cursor: 1,
        audit_cursor: 0,
        counters: Counters::default(),
        broken: None,
    };
    let root = load_root(&mut mirror)?;
    if root.version != super::FORMAT_VERSION {
        return Err("unsupported mirror schema version".into());
    }
    if !(1..=2).contains(&root.format) {
        return Err("unsupported mirror format".into());
    }
    if root.actor != actor {
        return Err("foreign actor for this mirror".into());
    }
    if root.views.is_empty() || root.current >= root.views.len() {
        return Err("mirror has no complete pinned view".into());
    }
    if root.current + 1 != root.views.len() {
        return Err("mirror view pointer is not the newest record".into());
    }
    mirror.format = root.format;
    mirror.branch = root.branch;
    mirror.views = root.views;
    mirror.current = root.current;
    mirror.deliveries = root.deliveries;
    mirror.pack_cursor = root.pack_cursor;
    mirror.move_cursor = root.move_cursor;
    mirror.audit_cursor = root.audit_cursor;
    mirror.counters.packs.set(root.packs);
    mirror.counters.moves.set(root.moves);
    mirror.counters.audited.set(root.audited);
    mirror.counters.writes.set(root.writes);
    let keys = load_keys(&mirror)?;
    mirror.keys = keys.into_iter().collect();
    let covered = mirror.views[mirror.current].local;
    if covered >= head(&mirror)? || mirror.view().branch != root.branch {
        return Err("impossible sealed mirror cut".into());
    }
    let mut local = 1;
    while local <= covered {
        if let Some(meta) = read_slot(&mirror, 'b', local)?
            && !meta.docs.is_empty()
        {
            mirror.branches.insert(meta.branch);
        }
        local += 1;
    }
    super::verify::verify(&mirror, leader)?;
    Ok(mirror)
}
