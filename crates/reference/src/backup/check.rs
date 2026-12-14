//! Deep validation of a root-shaped tree: membership, head, pending and domain.
//!
//! Every open here may replay a lagging projection into the view store, so this
//! runs only on a private throwaway copy, never on evidence or a published tree.

use std::path::Path;

use qoredb::quorum::Replica;
use qoredb::quorum::live::Learner;

use super::layout::Member;
use super::package::probe;
use super::seal::Seal;

/// Open every member as a closed member of `seal` and compare what it reports.
pub(super) fn validate(root: &Path, plan: &[Member], seal: &Seal) -> crate::Result<()> {
    for (m, member) in plan.iter().zip(&seal.members) {
        let ledger = probe(&root.join(m.name).join("ledger"))?;
        if ledger.config != seal.config {
            return Err(format!(
                "member {} reports a different configuration or domain",
                m.name
            ));
        }
        if ledger.member != member.member || ledger.term != member.term {
            return Err(format!(
                "member {} identity or term changed under restore",
                m.name
            ));
        }
        if ledger.head != member.head {
            return Err(format!("member {} head changed under restore", m.name));
        }
        if ledger.pending {
            return Err(format!("member {} is not closed", m.name));
        }
    }

    for (m, member) in plan.iter().zip(&seal.members) {
        if m.voter {
            let replica = crate::checked(Replica::open(&root.join(m.name), seal.config, m.id))
                .map_err(|error| format!("member {}: {error}", m.name))?;
            let snapshot = crate::checked(replica.snapshot())
                .map_err(|error| format!("member {} snapshot: {error}", m.name))?;
            if snapshot.member != m.id {
                return Err(format!(
                    "member {} opened as member {}",
                    m.name, snapshot.member
                ));
            }
            if snapshot.head != seal.head {
                return Err(format!(
                    "member {} head is {} but the seal holds {}",
                    m.name, snapshot.head.slot, seal.head.slot
                ));
            }
            if snapshot.pending.is_some() {
                return Err(format!(
                    "member {} still holds an unlearned ballot after restore",
                    m.name
                ));
            }
        } else {
            let learner = crate::checked(Learner::open(&root.join(m.name), seal.config))
                .map_err(|error| format!("learner {}: {error}", m.name))?;
            let snapshot = crate::checked(learner.snapshot())
                .map_err(|error| format!("learner {} snapshot: {error}", m.name))?;
            if snapshot.member != m.id || snapshot.term != 0 {
                return Err(format!(
                    "the preserved learner must be a fresh nonvoter at member {}",
                    m.id
                ));
            }
            if snapshot.head != member.head {
                return Err("learner head changed under restore".into());
            }
            if snapshot.pending.is_some() {
                return Err("learner holds an unlearned ballot".into());
            }
        }
    }
    Ok(())
}
