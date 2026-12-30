//! The owner sees its linked stream and branch metadata, not the source store.
use qoredb::{
    BranchCut, BranchOrder, BranchVersion, StoreId, TransactionOutcome, TransactionRequest,
};
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::delivery::{Fence, Grant, Owner, Router},
};
use std::ops::Range;

use super::history::FORK;

pub const ACTIVE: usize = 16;
pub const COUNT: usize = ACTIVE + 1;
pub const RANGE: Range<&str> = "r2/0010".."r2/0022";

fn bucket(key: &str) -> u16 {
    u16::from_str_radix(&sha256_hex(key.as_bytes())[..4], 16).unwrap() % ACTIVE as u16
}

pub fn entity_owner(key: &str) -> u16 {
    bucket(&format!("entity|{key}"))
}

pub fn receipt_owner(branch: &str, id: &str) -> u16 {
    // One router per domain. Physical partitioning is repeatable even
    // though reopened store and branch identifiers are freshly generated.
    bucket(&format!("receipt|{branch}|{id}"))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Decision {
    pub branch: StoreId,
    pub outcome: TransactionOutcome,
    pub order: Option<BranchOrder>,
    pub intent: String,
}

pub fn intent(cut: &BranchCut, base: u64, request: &TransactionRequest) -> String {
    sha256_hex(&serde_json::to_vec(&(cut.store_id, cut.branch_id, base, request)).unwrap())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Effect {
    Event(BranchVersion),
    Outcome(Decision),
}

pub type Payload = Vec<Effect>;

pub struct View<'a> {
    owners: &'a [Owner<Payload>],
    main: StoreId,
    grant: Grant,
    live: Fence,
    pub contacts: usize,
}

impl<'a> View<'a> {
    pub fn new(r: &Router, owners: &'a [Owner<Payload>], main: StoreId) -> Self {
        Self {
            owners,
            main,
            grant: r.grant(),
            live: r.fence(),
            contacts: 0,
        }
    }

    pub fn read(&mut self, owner: u16) -> Result<&'a [(u64, Payload)], String> {
        self.contacts += 1;
        self.owners[usize::from(owner)].view(&self.grant, &self.live)
    }

    fn events(&mut self, owner: u16, cut: &BranchCut) -> Result<Vec<&'a BranchVersion>, String> {
        if self.main != cut.store_id {
            return Err("foreign store".into());
        }
        let main = self.main;
        let visible = self
            .read(owner)?
            .iter()
            .flat_map(|(_, p)| p)
            .filter_map(|e| {
                let Effect::Event(v) = e else { return None };
                let seq = v.version.id.transaction;
                let inherited = v.origin_id == main && seq <= FORK;
                (seq <= cut.sequence && (v.origin_id == cut.branch_id || inherited)).then_some(v)
            })
            .collect();
        Ok(visible)
    }

    pub fn latest(
        &mut self,
        cut: &BranchCut,
        key: &str,
    ) -> Result<Option<&'a BranchVersion>, String> {
        Ok(self
            .events(entity_owner(key), cut)?
            .into_iter()
            .filter(|v| v.version.entity == key)
            .max_by_key(|v| v.version.id.transaction))
    }

    pub fn outcome(&mut self, tip: &BranchCut, id: &str) -> Result<Option<&'a Decision>, String> {
        let owner = receipt_owner(&tip.branch, id);
        Ok(self
            .read(owner)?
            .iter()
            .flat_map(|(_, p)| p)
            .find_map(|e| match e {
                Effect::Outcome(d)
                    if d.branch == tip.branch_id
                        && d.outcome.store_id == tip.store_id
                        && d.outcome.request_id == id =>
                {
                    Some(d)
                }
                _ => None,
            }))
    }

    pub fn range_on(&mut self, owner: u16, cut: &BranchCut) -> Result<bool, String> {
        Ok(self
            .events(owner, cut)?
            .iter()
            .any(|v| RANGE.contains(&v.version.entity.as_str())))
    }

    // Existence of a mutation, not existence of a live value. Check
    // every owner even on an early hit; do not expose a partial range.
    pub fn range_changed(&mut self, cut: &BranchCut) -> Result<bool, String> {
        let mut found = false;
        let mut gap = false;
        for i in 0..COUNT {
            match self.range_on(i as u16, cut) {
                Ok(changed) => found |= changed,
                Err(_) => gap = true,
            }
        }
        if gap {
            Err("range has missing coverage".into())
        } else {
            Ok(found)
        }
    }
}
