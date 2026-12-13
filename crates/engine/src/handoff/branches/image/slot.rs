//! Catalog capture, tag history and owner staging for one image.

use crate::handoff::Seal;
use crate::handoff::node;
use crate::handoff::owner::Call;
use crate::{CommitRequest, Cut, PageLimits, Version};

use super::*;

/// One publish or two adjacent tags.
const FEED: PageLimits = PageLimits {
    rows: 2,
    bytes: 32 * 1024 * 1024,
    examined: 2,
};

impl<T: Transport> BranchStore<T> {
    /// Nonmoving Batch publication with Roots blocks under the quorum profile.
    pub(super) fn quorum_only(&self) -> Result<()> {
        let state = &self.publisher.state;
        if state.profile.as_deref() != Some(REPLICATED) || self.plan != Plan::Roots {
            return Err(Error::Invalid);
        }
        if state.arm != Design::Batch || state.pin.epoch != 1 {
            return Err(Error::Conflict);
        }
        if !matches!(state.phase, Phase::Active) {
            return Err(Error::Conflict);
        }
        Ok(())
    }

    /// The catalog publish request of one checkpoint, verbatim.
    pub(super) fn capture(&self, checkpoint: u64) -> Result<CommitRequest> {
        let pin = self.publisher.pin();
        let cut = Cut {
            store_id: pin.domain,
            sequence: checkpoint,
        };
        let after = checkpoint.checked_sub(1).ok_or(Error::Limit)?;
        let page = self
            .publisher
            .catalog
            .feed(cut, after, FEED)
            .map_err(core)?;
        if page.next.is_some() || page.items.len() != 1 {
            return Err(Error::Gap);
        }
        let mut items = page.items;
        let tx = items.pop().ok_or(Error::Gap)?;
        if tx.sequence != checkpoint
            || tx.store_id != pin.domain
            || tx.request_id != format!("publish/{checkpoint}")
        {
            return Err(Error::Gap);
        }
        let mutations = tx
            .events
            .into_iter()
            .map(|version| Mutation {
                entity: version.entity,
                event_time: version.event_time,
                operation: version.operation,
            })
            .collect();
        Ok(CommitRequest {
            request_id: tx.request_id,
            mutations,
        })
    }

    /// The tag installed at the predecessor slot, taken from the catalog.
    pub(super) fn prior(&self, slot: u64, tag: &str) -> Result<Option<String>> {
        let domain = self.publisher.state.pin.domain;
        let checkpoint = slot.checked_add(2).ok_or(Error::Limit)?;
        let cut = Cut {
            store_id: domain,
            sequence: checkpoint,
        };
        let page = self
            .publisher
            .catalog
            .history(cut, APPLIED, slot, FEED)
            .map_err(core)?;
        if page.next.is_some() {
            return Err(Error::Gap);
        }
        let rows = page.items;
        if rows.len() != if slot == 1 { 1 } else { 2 } {
            return Err(Error::Gap);
        }
        let current = rows.last().ok_or(Error::Gap)?;
        if current.id.transaction != checkpoint || bound(current)? != tag {
            return Err(Error::Mismatch);
        }
        if slot == 1 {
            return Ok(None);
        }
        let older = rows.first().ok_or(Error::Gap)?;
        if older.id.transaction != checkpoint - 1 {
            return Err(Error::Gap);
        }
        Ok(Some(bound(older)?))
    }

    /// The policy revision this checkpoint serves.
    pub(super) fn policy_at(&self, checkpoint: u64) -> Result<u64> {
        let domain = self.publisher.state.pin.domain;
        let cut = Cut {
            store_id: domain,
            sequence: checkpoint,
        };
        let version = self
            .publisher
            .catalog
            .point(cut, ACCESS, Selector::Latest)
            .map_err(core)?
            .ok_or(Error::Gap)?;
        let policy: Policy = parse(version.operation.payload().ok_or(Error::Gap)?)?;
        Ok(policy.revision)
    }

    /// Stage the immutable objects and read each one back by its pinned digest.
    pub(super) fn stage(&mut self, seal: &Seal, image: &Image) -> Result<()> {
        for (route, piece) in image.pieces.iter().enumerate() {
            let Some(piece) = piece else { continue };
            let key = seal.objects[route].as_deref().ok_or(Error::Mismatch)?;
            let owner = node(seal.epoch, route);
            let objects = vec![piece.text.clone()];
            self.publisher
                .transport
                .exchange(
                    owner,
                    Call::Put {
                        epoch: seal.epoch,
                        objects,
                    },
                )
                .map_err(Fault::from)?;
            self.publisher.work.puts += 1;
            if self.publisher.fetch(owner, key)? != piece.text {
                return Err(Error::Mismatch);
            }
        }
        Ok(())
    }
}

fn bound(version: &Version) -> Result<String> {
    parse(version.operation.payload().ok_or(Error::Gap)?)
}

fn core(error: crate::Error) -> Error {
    Error::Storage(Fault::from(error))
}
