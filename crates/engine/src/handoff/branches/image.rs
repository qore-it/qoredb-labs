//! Exact catalog mutations and referenced immutable fragments for a learned slot.

mod check;
mod slot;
#[cfg(test)]
mod tests;

use crate::handoff::node;
use crate::handoff::replay::assemble;
use crate::{CommitRequest, StoreId};

use super::*;
use check::{blocks, check_common, check_state, marker, single, slot_seal};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Image {
    domain: StoreId,
    slot: u64,
    tag: String,
    prior: Option<String>,
    checkpoint: u64,
    receipt: Receipt,
    policy: u64,
    commitment: String,
    pieces: [Option<Piece>; 2],
    request: CommitRequest,
}

/// One immutable lane fragment, kept as the text the owner stores.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Piece {
    route: u8,
    text: String,
}

impl<T: Transport> BranchStore<T> {
    /// Capture one applied slot, including a slot below the serving tip.
    pub(crate) fn image(&mut self, slot: u64, tag: &str) -> Result<Image> {
        self.quorum_only()?;
        let pin = self.publisher.pin();
        let checkpoint = slot.checked_add(2).ok_or(Error::Limit)?;
        if slot == 0 || slot > pin.through || pin.group < slot || pin.checkpoint < checkpoint {
            return Err(Error::Stale);
        }
        let request = self.capture(checkpoint)?;
        let prior = self.prior(slot, tag)?;
        let seal = self.publisher.seal(slot)?;
        if encode(&slot_seal(&request.mutations, slot)?)? != encode(&seal)? {
            return Err(Error::Mismatch);
        }
        let mut pieces = [None, None];
        for (route, link) in seal.objects.iter().enumerate() {
            let Some(key) = link else { continue };
            let text = self.publisher.fetch(node(seal.epoch, route), key)?;
            pieces[route] = Some(Piece {
                route: route as u8,
                text,
            });
        }
        let group = assemble(&seal, blocks(&pieces, &seal)?).map_err(|_| Error::Mismatch)?;
        let item = single(&group, slot)?;
        let marker = marker(item)?;
        check_common(
            &request.mutations,
            item,
            &marker,
            &seal,
            slot,
            tag,
            pin.domain,
        )?;
        Ok(Image {
            domain: pin.domain,
            slot,
            tag: tag.to_owned(),
            prior,
            checkpoint,
            receipt: Receipt {
                store_id: pin.domain,
                sequence: slot,
                events: u16::try_from(item.changes.len() - 1).map_err(|_| Error::Limit)?,
            },
            policy: self.policy_at(checkpoint)?,
            commitment: seal.commitment.clone(),
            pieces,
            request,
        })
    }

    /// Install one image onto the applied predecessor. The exact mutations are
    /// published in one commit; no index is recomputed.
    pub(crate) fn install_image(&mut self, image: &Image, slot: u64, tag: &str) -> Result<()> {
        self.quorum_only()?;
        let pin = self.publisher.pin();
        image.bind(pin.domain, slot, tag)?;
        if pin.through == slot {
            return match self.installed()?.as_deref() {
                Some(known) if known == tag => Ok(()),
                _ => Err(Error::Mismatch),
            };
        }
        if pin.through.checked_add(1) != Some(slot) || pin.group != pin.through {
            return Err(Error::Stale);
        }
        if pin.checkpoint.checked_add(1) != Some(image.checkpoint) {
            return Err(Error::Stale);
        }
        if self.installed()?.as_deref() != image.prior.as_deref() {
            return Err(Error::Mismatch);
        }
        let (next, mutations) = image.split()?;
        let seal = slot_seal(&mutations, slot)?;
        if seal.domain != pin.domain
            || seal.arm != Design::Batch
            || seal.group != slot
            || seal.first != slot
            || seal.count != 1
            || seal.epoch != pin.epoch
            || seal.previous != pin.commitment
            || seal.previous_left != self.publisher.state.last_left
            || seal.commitment != image.commitment
        {
            return Err(Error::Mismatch);
        }
        let group = assemble(&seal, blocks(&image.pieces, &seal)?).map_err(|_| Error::Mismatch)?;
        let item = single(&group, slot)?;
        let marker = marker(item)?;
        check_common(&mutations, item, &marker, &seal, slot, tag, pin.domain)?;
        if image.receipt.events
            != u16::try_from(item.changes.len() - 1).map_err(|_| Error::Limit)?
        {
            return Err(Error::Mismatch);
        }
        let policy = self.check_serving(&mutations, item, &marker, &pin, image)?;
        check_state(&next, &pin, self.publisher.state.last_left, image, &seal)?;
        self.stage(&seal, image)?;
        let expectation = encode(&policy)?;
        self.publisher.persist(next, mutations)?;
        let now = self.publisher.pin();
        if now.through != slot
            || now.checkpoint != image.checkpoint
            || now.commitment != seal.commitment
        {
            return Err(Error::Gap);
        }
        let access: Policy = self
            .publisher
            .at(&now, ACCESS, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if encode(&access)? != expectation {
            return Err(Error::Mismatch);
        }
        self.policy = access;
        self.heat.clear();
        Ok(())
    }
}

impl Image {
    pub(crate) fn bind_command(
        &self,
        actor: u32,
        request: &Request,
        slot: u64,
        tag: &str,
    ) -> Result<()> {
        self.bind(request.base.cut.domain, slot, tag)?;
        let seal = slot_seal(&self.request.mutations, slot)?;
        if seal.count != 1 {
            return Err(Error::Mismatch);
        }
        let group = assemble(&seal, blocks(&self.pieces, &seal)?).map_err(|_| Error::Mismatch)?;
        let item = single(&group, slot)?;
        let marker = marker(item)?;
        if item.id != request.id || marker.request_hash != digest(&encode(&(actor, request))?) {
            return Err(Error::Mismatch);
        }
        match (&request.action, marker.kind) {
            (Action::Fork { child, owner }, Kind::Fork) if marker.branch == *child => {
                let (_, text) = check::find(&self.request.mutations, &anchor_key(*child))?;
                let anchor: Anchor = parse(text)?;
                if anchor.parent.as_ref() != Some(&request.base) || anchor.owner != *owner {
                    return Err(Error::Mismatch);
                }
            }
            (Action::Policy(rule), Kind::Policy(actual))
                if *rule == actual && marker.branch == 0 => {}
            (Action::Update(writes), Kind::Update)
                if marker.branch == request.base.branch
                    && writes.len() + 1 == item.changes.len() =>
            {
                for (write, change) in writes.iter().zip(&item.changes) {
                    let (_, edit): (Option<VersionId>, Edit) =
                        parse(change.value.as_deref().ok_or(Error::Gap)?)?;
                    if change.key != write.key || change.time != write.time || edit != write.edit {
                        return Err(Error::Mismatch);
                    }
                }
            }
            _ => return Err(Error::Mismatch),
        }
        Ok(())
    }

    /// Bind the image to the store, slot, tag and checkpoint it claims.
    fn bind(&self, domain: StoreId, slot: u64, tag: &str) -> Result<()> {
        let checkpoint = slot.checked_add(2).ok_or(Error::Limit)?;
        if self.domain != domain
            || self.slot != slot
            || self.tag != tag
            || self.checkpoint != checkpoint
            || self.request.request_id != format!("publish/{checkpoint}")
        {
            return Err(Error::Mismatch);
        }
        if self.receipt.store_id != domain || self.receipt.sequence != slot {
            return Err(Error::Mismatch);
        }
        if self.pieces.iter().all(Option::is_none) {
            return Err(Error::Mismatch);
        }
        Ok(())
    }

    /// The post-slot state and the exact mutation prefix before its root row.
    fn split(&self) -> Result<(State, Vec<Mutation>)> {
        let (last, prefix) = self.request.mutations.split_last().ok_or(Error::Mismatch)?;
        if last.entity != ROOT || prefix.iter().any(|m| m.entity == ROOT) {
            return Err(Error::Mismatch);
        }
        if last.event_time.is_some() || !matches!(last.operation, crate::Operation::Put { .. }) {
            return Err(Error::Mismatch);
        }
        let text = last.operation.payload().ok_or(Error::Mismatch)?;
        let next: State = parse(text)?;
        if encode(&next)? != text {
            return Err(Error::Mismatch);
        }
        Ok((next, prefix.to_vec()))
    }
}
