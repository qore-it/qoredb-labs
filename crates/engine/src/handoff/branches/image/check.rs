//! Predecessor-bound verification of the serving indexes a slot publishes.

use std::collections::{BTreeMap, BTreeSet};

use crate::handoff::{Fragment, Group, Seal};

use super::block::{Block, Layers, Meta, tokenize};
use super::*;

/// Keys per tile; the directory addresses a block by `key / 8`.
const TILE: u8 = 8;

impl<T: Transport> BranchStore<T> {
    /// Reconstruct the serving indexes of the slot and return the policy it
    /// leaves. Every branch, directory and block link is bound to the applied
    /// predecessor; no block is rebuilt.
    pub(super) fn check_serving(
        &mut self,
        mutations: &[Mutation],
        item: &Intent,
        marker: &Marker,
        pin: &Pin,
        image: &Image,
    ) -> Result<Policy> {
        let slot = image.slot;
        let mut expected = BTreeMap::new();
        expected.insert(APPLIED.to_owned(), (None, encode(&image.tag)?));
        expected.insert(format!("id/{}", item.id), (None, slot.to_string()));
        let seal_key = format!("seal/{slot}");
        let (_, seal_text) = find(mutations, &seal_key)?;
        expected.insert(seal_key, (None, seal_text.to_owned()));
        let policy = match &marker.kind {
            Kind::Control => return Err(Error::Invalid),
            Kind::Update => self.update_slot(mutations, item, marker, pin, image, &mut expected)?,
            Kind::Fork => self.fork_slot(mutations, marker, pin, image, &mut expected)?,
            Kind::Policy(rule) => {
                if marker.branch != 0 || marker.prior != 0 {
                    return Err(Error::Mismatch);
                }
                let (_, text) = find(mutations, ACCESS)?;
                let want = self.changed_policy(rule, slot)?;
                if encode(&want)? != text {
                    return Err(Error::Mismatch);
                }
                expected.insert(ACCESS.to_owned(), (None, text.to_owned()));
                want
            }
        };
        if policy.revision != image.policy {
            return Err(Error::Mismatch);
        }
        exact(mutations, &expected)?;
        Ok(policy)
    }

    fn update_slot(
        &mut self,
        mutations: &[Mutation],
        item: &Intent,
        marker: &Marker,
        pin: &Pin,
        image: &Image,
        expected: &mut BTreeMap<String, (Option<i64>, String)>,
    ) -> Result<Policy> {
        let branch = marker.branch;
        let prior = self.anchor(branch, pin)?.ok_or(Error::Mismatch)?;
        if marker.prior != prior.head {
            return Err(Error::Mismatch);
        }
        let view = View {
            branch,
            cut: pin.clone(),
            policy: self.policy.revision,
        };
        let mut want = self.directory(&view, &prior)?;
        let (_, dir_text) = find(mutations, &directory_key(branch))?;
        let (_, anchor_text) = find(mutations, &anchor_key(branch))?;
        let mut want_anchor = prior;
        let documents = item.changes.len() - 1;
        if !(1..=7).contains(&documents) {
            return Err(Error::Mismatch);
        }
        for (ordinal, change) in item.changes[..documents].iter().enumerate() {
            if change.key == MARKER {
                return Err(Error::Mismatch);
            }
            let value = change.value.as_deref().ok_or(Error::Mismatch)?;
            if value.len() > 4096 {
                return Err(Error::Mismatch);
            }
            let (previous, edit) = parse::<(Option<VersionId>, Edit)>(value)?;
            let id = VersionId {
                transaction: image.slot,
                ordinal: ordinal as u16,
            };
            let length = match &edit {
                Edit::Put(text) | Edit::Restore(text) => {
                    Some(u32::try_from(tokenize(text).len()).map_err(|_| Error::Limit)?)
                }
                Edit::Delete(_) => None,
                Edit::Denied | Edit::Erased => return Err(Error::Mismatch),
            };
            let tile = change.key / TILE;
            let path = format!("block/{branch}/{tile}/base");
            let (_, block_text) = find(mutations, &path)?;
            let block: Block = parse(block_text)?;
            let entries = Layers {
                base: block,
                delta: Block::default(),
            }
            .entries();
            let meta = Meta {
                id,
                previous,
                time: change.time,
                length,
            };
            if entries.get(&change.key) != Some(&meta) {
                return Err(Error::Mismatch);
            }
            expected.insert(path.clone(), (None, block_text.to_owned()));
            want.insert(
                tile,
                Tile {
                    base: Link {
                        path,
                        checkpoint: image.checkpoint,
                        checksum: digest(block_text),
                    },
                    delta: None,
                },
            );
            want_anchor.private_keys.insert(change.key);
            expected.insert(
                version_key(branch, change.key),
                (Some(change.time), encode(&id)?),
            );
        }
        if encode(&want)? != dir_text {
            return Err(Error::Mismatch);
        }
        want_anchor.head = image.slot;
        want_anchor.projection = digest(dir_text);
        if encode(&want_anchor)? != anchor_text {
            return Err(Error::Mismatch);
        }
        expected.insert(directory_key(branch), (None, dir_text.to_owned()));
        expected.insert(anchor_key(branch), (None, anchor_text.to_owned()));
        Ok(self.policy.clone())
    }

    fn fork_slot(
        &mut self,
        mutations: &[Mutation],
        marker: &Marker,
        pin: &Pin,
        image: &Image,
        expected: &mut BTreeMap<String, (Option<i64>, String)>,
    ) -> Result<Policy> {
        let child = marker.branch;
        if marker.prior != 0 || self.anchor(child, pin)?.is_some() {
            return Err(Error::Mismatch);
        }
        let (_, anchor_text) = find(mutations, &anchor_key(child))?;
        let (_, dir_text) = find(mutations, &directory_key(child))?;
        let fork: Anchor = parse(anchor_text)?;
        let parent = fork.parent.clone().ok_or(Error::Mismatch)?;
        if parent.branch == child || parent.policy != image.policy {
            return Err(Error::Mismatch);
        }
        let base = self
            .anchor(parent.branch, &parent.cut)?
            .ok_or(Error::Mismatch)?;
        if base.head > parent.cut.through {
            return Err(Error::Mismatch);
        }
        let base_view = View {
            branch: parent.branch,
            cut: parent.cut.clone(),
            policy: parent.policy,
        };
        if encode(&self.directory(&base_view, &base)?)? != dir_text {
            return Err(Error::Mismatch);
        }
        let mut ancestors = base.ancestors;
        if ancestors.len() >= 32 {
            return Err(Error::Limit);
        }
        ancestors.insert(
            parent.branch,
            Upper {
                through: parent.cut.through,
                checkpoint: parent.cut.checkpoint,
            },
        );
        let want = Anchor {
            owner: fork.owner,
            parent: Some(parent),
            ancestors,
            private_keys: BTreeSet::new(),
            head: image.slot,
            projection: digest(dir_text),
        };
        if encode(&want)? != anchor_text {
            return Err(Error::Mismatch);
        }
        expected.insert(anchor_key(child), (None, anchor_text.to_owned()));
        expected.insert(directory_key(child), (None, dir_text.to_owned()));
        Ok(self.policy.clone())
    }
}

/// The seal mutation the request publishes for this slot.
pub(super) fn slot_seal(mutations: &[Mutation], slot: u64) -> Result<Seal> {
    let (_, text) = find(mutations, &format!("seal/{slot}"))?;
    parse(text)
}

/// The fragment bodies, each checked against the digest its seal claims.
pub(super) fn blocks(pieces: &[Option<Piece>; 2], seal: &Seal) -> Result<[Option<Fragment>; 2]> {
    let mut out = [None, None];
    for (route, link) in seal.objects.iter().enumerate() {
        let Some(key) = link else {
            if pieces[route].is_some() {
                return Err(Error::Mismatch);
            }
            continue;
        };
        let piece = pieces[route].as_ref().ok_or(Error::Mismatch)?;
        if usize::from(piece.route) != route || digest(&piece.text) != *key {
            return Err(Error::Mismatch);
        }
        let block: Fragment = parse(&piece.text)?;
        if block.commitment != seal.commitment || block.lane != route || block.values.is_empty() {
            return Err(Error::Mismatch);
        }
        out[route] = Some(block);
    }
    Ok(out)
}

/// One slot holds exactly one intent.
pub(super) fn single(group: &Group, slot: u64) -> Result<&Intent> {
    if group.number != slot || group.first != slot || group.items.len() != 1 {
        return Err(Error::Mismatch);
    }
    group.items.first().ok_or(Error::Mismatch)
}

/// The control record every slot change set ends with.
pub(super) fn marker(item: &Intent) -> Result<Marker> {
    if item.changes.is_empty() || item.changes.len() > 8 {
        return Err(Error::Mismatch);
    }
    let documents = item.changes.len() - 1;
    let control = &item.changes[documents];
    if control.key != MARKER {
        return Err(Error::Mismatch);
    }
    let marker: Marker = parse(control.value.as_deref().ok_or(Error::Mismatch)?)?;
    if matches!(marker.kind, Kind::Update) != (documents > 0) {
        return Err(Error::Mismatch);
    }
    Ok(marker)
}

/// Bindings that hold without the predecessor: the applied tag, the request
/// id index, the pinned seal and the ordered ticket.
pub(super) fn check_common(
    mutations: &[Mutation],
    item: &Intent,
    marker: &Marker,
    seal: &Seal,
    slot: u64,
    tag: &str,
    domain: StoreId,
) -> Result<()> {
    if marker.prior >= slot {
        return Err(Error::Mismatch);
    }
    let (_, applied) = find(mutations, APPLIED)?;
    if parse::<String>(applied)? != tag {
        return Err(Error::Mismatch);
    }
    let (_, id) = find(mutations, &format!("id/{}", item.id))?;
    if id != slot.to_string() {
        return Err(Error::Mismatch);
    }
    if seal.domain != domain
        || seal.arm != Design::Batch
        || seal.group != slot
        || seal.first != slot
        || seal.count != 1
        || seal.epoch == 0
        || seal.previous_left >= slot
    {
        return Err(Error::Mismatch);
    }
    let ordered = seal.ordered.as_ref().ok_or(Error::Mismatch)?;
    let ticket = ordered
        .first()
        .filter(|_| ordered.len() == 1)
        .ok_or(Error::Mismatch)?;
    let keys: Vec<u8> = item.changes.iter().map(|c| c.key).collect();
    if ticket.slot != 0 || ticket.id != item.id || ticket.keys != keys {
        return Err(Error::Mismatch);
    }
    Ok(())
}

/// The local state the slot must leave behind.
pub(super) fn check_state(
    next: &State,
    pin: &Pin,
    last_left: u64,
    image: &Image,
    seal: &Seal,
) -> Result<()> {
    if next.arm != Design::Batch || next.profile.as_deref() != Some(REPLICATED) {
        return Err(Error::Mismatch);
    }
    if !matches!(next.phase, Phase::Active) {
        return Err(Error::Mismatch);
    }
    if next.pin.domain != pin.domain || next.pin.epoch != pin.epoch {
        return Err(Error::Mismatch);
    }
    if next.pin.through != image.slot
        || next.pin.group != image.slot
        || next.pin.checkpoint != image.checkpoint
    {
        return Err(Error::Mismatch);
    }
    if next.pin.commitment != seal.commitment {
        return Err(Error::Mismatch);
    }
    let moved = if seal.objects[0].is_some() {
        image.slot
    } else {
        last_left
    };
    if next.last_left != moved {
        return Err(Error::Mismatch);
    }
    Ok(())
}

/// The request holds exactly these entities and payloads, nothing else.
pub(super) fn exact(
    mutations: &[Mutation],
    expected: &BTreeMap<String, (Option<i64>, String)>,
) -> Result<()> {
    if mutations.len() != expected.len() {
        return Err(Error::Mismatch);
    }
    let mut found = BTreeSet::new();
    for mutation in mutations {
        let want = expected.get(&mutation.entity).ok_or(Error::Mismatch)?;
        if !found.insert(&mutation.entity)
            || !matches!(mutation.operation, crate::Operation::Put { .. })
            || mutation.event_time != want.0
            || mutation.operation.payload() != Some(want.1.as_str())
        {
            return Err(Error::Mismatch);
        }
    }
    Ok(())
}

/// One required entity, refused if it appears twice.
pub(super) fn find<'a>(mutations: &'a [Mutation], entity: &str) -> Result<(Option<i64>, &'a str)> {
    let mut found = None;
    for mutation in mutations {
        if mutation.entity == entity {
            if found.is_some() {
                return Err(Error::Mismatch);
            }
            found = Some((
                mutation.event_time,
                mutation.operation.payload().ok_or(Error::Mismatch)?,
            ));
        }
    }
    found.ok_or(Error::Mismatch)
}
