//! Protocol guards shared by the coordinator, recovery and controls.

use crate::format::Frame;
use crate::model::{self, Intent};
use crate::publish::Successor;
use crate::store::{self, POSITIONS};
use std::path::Path;

pub fn refuse_premature(dir: &Path) -> store::Result<()> {
    if dir.join("expected.json").exists() {
        return Err("premature output: an expected-history file is present".into());
    }
    if dir.join("client/reply.json").try_exists()? {
        let through = store::read_if(&dir.join("installed/head.json"))?
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .and_then(|head| head["through"].as_u64())
            .unwrap_or(0);
        if through != u64::from(POSITIONS) {
            return Err(format!(
                "partial exposure: client reply observed at installed position {through}"
            )
            .into());
        }
    }
    Ok(())
}

/// A client-visible reply requires a majority-accepted and matching installation.
pub fn exposure_guard(majority: bool, installed: bool, client_reply: bool) -> store::Result<()> {
    if client_reply && !(majority && installed) {
        return Err("partial exposure: reply before majority and matching installation".into());
    }
    Ok(())
}

/// A candidate that lacks the external continuation, or one that disagrees with its
/// planned wave, cannot be published even if its predecessor is still accepted.
pub fn publishable_candidate(choice: &str, members: usize, planned: usize) -> store::Result<()> {
    if choice == "pending-client" || members == 0 {
        return Err("premature publication: the external continuation is missing".into());
    }
    if members != planned {
        return Err("candidate does not cover its planned wave".into());
    }
    Ok(())
}

pub fn admit(intent: &Intent, keys: &[&str]) -> store::Result<()> {
    if !model::authorized(intent, keys) {
        return Err(format!("intent {} is not authorized", intent.id).into());
    }
    Ok(())
}

pub fn admit_all(intents: &[Intent], keys: &[&str]) -> store::Result<()> {
    if intents.len() > usize::from(POSITIONS) {
        return Err("too many submitted intents".into());
    }
    for intent in intents {
        admit(intent, keys)?;
    }
    Ok(())
}

/// Private work prepared against an unaccepted predecessor cannot be published
/// until that predecessor is revalidated.
pub fn revalidate(successor: &Successor, predecessor: &Frame, published: &Frame) -> bool {
    successor.parent_state == predecessor.state
        && successor.parent_feed == predecessor.feed
        && published.prev == predecessor.digest
        && successor.positions == published.positions
        && successor.members == published.members
        && successor.entries == published.entries
        && successor.state == published.state
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_intents_and_premature_outputs_are_refused() {
        let good = model::client_tail(7).remove(0);
        let unknown = model::unknown_tail().remove(0);
        assert!(admit(&good, &[model::CLIENT_KEY]).is_ok());
        assert!(admit(&unknown, &[model::SERVER_KEY, model::CLIENT_KEY]).is_err());
        assert!(exposure_guard(false, true, true).is_err());
        assert!(exposure_guard(true, false, true).is_err());
        assert!(exposure_guard(true, true, true).is_ok());
        assert!(exposure_guard(true, true, false).is_ok());
        assert!(publishable_candidate("pending-client", 0, 2).is_err());
        assert!(publishable_candidate("known", 0, 2).is_err());
        assert!(publishable_candidate("known", 2, 2).is_ok());
    }
}
