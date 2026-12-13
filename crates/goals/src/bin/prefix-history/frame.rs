//! Content-bound frames and the prepared-state envelope.

use crate::model::{self, CLIENT_KEY, Entry, Intent, Root, SERVER_KEY};
use crate::store::{Layout, POLICY};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub const MAX_WAVE: usize = 6;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frame {
    pub layout: String,
    pub generation: u64,
    pub policy: u64,
    pub prev: String,
    pub positions: Vec<u64>,
    pub members: Vec<Intent>,
    pub entries: Vec<Entry>,
    pub state: String,
    pub feed: String,
    pub coverage: u64,
    pub digest: String,
}

#[derive(Serialize)]
struct Body<'a> {
    layout: &'a str,
    generation: u64,
    policy: u64,
    prev: &'a str,
    positions: &'a [u64],
    members: &'a [Intent],
    entries: &'a [Entry],
    state: &'a str,
    feed: &'a str,
    coverage: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stored {
    pub frame: Frame,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<Root>,
}

impl Frame {
    pub fn seal(
        layout: Layout,
        generation: u64,
        prev: &str,
        members: Vec<Intent>,
        entries: Vec<Entry>,
        root: &Root,
    ) -> Frame {
        let mut frame = Frame {
            layout: layout.name().to_string(),
            generation,
            policy: POLICY,
            prev: prev.to_string(),
            positions: members.iter().map(|intent| intent.position).collect(),
            members,
            entries,
            state: root.state_sha256(),
            feed: root.feed_sha256(),
            coverage: root.through,
            digest: String::new(),
        };
        frame.digest = compute(&frame);
        frame
    }

    pub fn bytes(&self) -> Vec<u8> {
        serde_json::to_vec(self).expect("frame serializes")
    }

    pub fn reseal(mut self) -> Frame {
        self.digest = compute(&self);
        self
    }

    pub fn check_shape(&self) -> std::result::Result<(), &'static str> {
        if self.digest != compute(self) {
            return Err("corrupt");
        }
        if self.positions.is_empty()
            || self.generation == 0
            || self.positions.len() != self.members.len()
            || self.members.len() != self.entries.len()
        {
            return Err("shape");
        }
        if self.coverage != self.positions.last().copied().unwrap_or(0) {
            return Err("shape");
        }
        for (index, (member, entry)) in self.members.iter().zip(&self.entries).enumerate() {
            if member.position != self.positions[index]
                || entry.position != member.position
                || entry.id != member.id
                || !(1..=model::POSITIONS).contains(&member.position)
            {
                return Err("shape");
            }
            if index > 0 && self.positions[index] != self.positions[index - 1] + 1 {
                return Err("shape");
            }
        }
        if self.positions.len() > MAX_WAVE {
            return Err("shape");
        }
        Ok(())
    }

    pub fn verify(&self, layout: Layout, prev: &str) -> std::result::Result<(), &'static str> {
        self.check_shape()?;
        if self.layout != layout.name() {
            return Err("shape");
        }
        if self.policy != POLICY {
            return Err("stale-policy");
        }
        if self.prev != prev {
            return Err("wrong-parent");
        }
        if !self
            .members
            .iter()
            .all(|intent| model::authorized(intent, &[SERVER_KEY, CLIENT_KEY]))
        {
            return Err("unauthorized");
        }
        Ok(())
    }
}

fn compute(frame: &Frame) -> String {
    let body = Body {
        layout: &frame.layout,
        generation: frame.generation,
        policy: frame.policy,
        prev: &frame.prev,
        positions: &frame.positions,
        members: &frame.members,
        entries: &frame.entries,
        state: &frame.state,
        feed: &frame.feed,
        coverage: frame.coverage,
    };
    sha256_hex(
        &qoredb_goals::canonical::canonical_json(&body)
            .expect("frame body serializes")
            .into_bytes(),
    )
}

pub(crate) fn solo_name(frame: &Frame) -> String {
    format!(
        "decisions/{:02}-{:03}.json",
        frame.positions.first().copied().unwrap_or(0),
        frame.generation
    )
}

pub(crate) fn image_name(frame: &Frame) -> String {
    format!(
        "images/{:03}-{}.json",
        frame.generation,
        &frame.digest[..16]
    )
}

pub(crate) fn stored_path(voter: &Path, layout: Layout, frame: &Frame) -> PathBuf {
    match layout {
        Layout::Solo => voter.join(solo_name(frame)),
        Layout::Log => voter.join("chain.jsonl"),
        Layout::Image => voter.join(image_name(frame)),
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StateView {
    pub values: BTreeMap<String, i64>,
    pub inserted: Vec<String>,
    pub withdrawn: BTreeSet<String>,
    pub through: u64,
}

impl StateView {
    pub fn of(root: &Root) -> StateView {
        StateView {
            values: root.values.clone(),
            inserted: root.inserted.clone(),
            withdrawn: root.withdrawn.clone(),
            through: root.through,
        }
    }
}
