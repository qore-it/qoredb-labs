//! Current grants at each checkpoint; erasure also fences historical reads.

use crate::model::{History, PolicyChange};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Allowed,
    Denied,
    Erased,
}

impl KeyState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Allowed => "allowed",
            Self::Denied => "denied",
            Self::Erased => "erased",
        }
    }

    pub fn allowed(self) -> bool {
        self == Self::Allowed
    }
}

#[derive(Clone, Debug)]
pub struct Grant {
    pub policy: u64,
    pub denied: BTreeSet<u32>,
    pub blocked: BTreeSet<u32>,
    pub erased: BTreeSet<u32>,
}

impl Grant {
    pub fn at(history: &History, policy: u64) -> Self {
        let mut grant = Self {
            policy,
            denied: BTreeSet::new(),
            blocked: BTreeSet::new(),
            erased: BTreeSet::new(),
        };
        for record in &history.policies {
            match record.change {
                PolicyChange::Erase(key) => {
                    grant.erased.insert(key);
                }
                PolicyChange::Deny(key, true) if record.id <= policy => {
                    grant.denied.insert(key);
                }
                PolicyChange::Deny(key, false) if record.id <= policy => {
                    grant.denied.remove(&key);
                }
                PolicyChange::Block(branch, true) if record.id <= policy => {
                    grant.blocked.insert(branch);
                }
                PolicyChange::Block(branch, false) if record.id <= policy => {
                    grant.blocked.remove(&branch);
                }
                _ => {}
            }
        }
        grant
    }

    pub fn current(history: &History) -> Self {
        Self::at(history, history.policy_tip)
    }

    pub fn state(&self, key: u32) -> KeyState {
        if self.erased.contains(&key) {
            KeyState::Erased
        } else if self.denied.contains(&key) {
            KeyState::Denied
        } else {
            KeyState::Allowed
        }
    }
}
