//! Content-addressed bodies for the three quorum arms.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Mutex;
use std::thread;

use super::{Command, Design, Failure, Head, Result, Work, encode};
use crate::handoff::branches::{Action, Edit};
use crate::handoff::owner::{Call, Owner, Refusal, digest};

mod decode;
mod parts;

pub(super) use parts::Stored;
use parts::{Body, Detached, Entry, Fragment, Participant, Ref, Slot, Tag, Ticket};

#[cfg(test)]
mod tests;

/// Immutable objects live at the owner's initial epoch only.
const EPOCH: u64 = 1;
const LANES: usize = 2;
/// The branch write contract: one request carries 1..=7 distinct keys.
const MAX_WRITES: usize = 7;
const MAX_VALUE: usize = 4096;
/// The branch path reserves this key for its own marker.
const RESERVED_KEY: u8 = 255;

/// Immutable body stores for one voter. `Complete` keeps no separate bodies.
pub(super) struct Bodies {
    design: Design,
    lanes: [Option<Mutex<Owner>>; LANES],
}

impl Bodies {
    pub(super) fn frames(&self) -> Result<u64> {
        let mut bytes = 0;
        for lane in self.lanes.iter().flatten() {
            let text = lane
                .lock()
                .map_err(|_| Failure::Unavailable)?
                .handle(Call::Info)
                .map_err(cause)?;
            let info: crate::StoreInfo =
                serde_json::from_str(&text).map_err(|_| Failure::Corrupt)?;
            bytes += info.stored_frame_bytes;
        }
        Ok(bytes)
    }

    pub(super) fn create(path: &Path, design: Design) -> Result<Self> {
        Self::build(path, design, Owner::create)
    }

    pub(super) fn open(path: &Path, design: Design) -> Result<Self> {
        Self::build(path, design, Owner::open)
    }

    fn build(
        path: &Path,
        design: Design,
        open: fn(&Path) -> std::result::Result<Owner, Refusal>,
    ) -> Result<Self> {
        let mut lanes = [None, None];
        if design != Design::Complete {
            for (lane, name) in ["l", "r"].into_iter().enumerate() {
                lanes[lane] = Some(Mutex::new(open(&path.join(name)).map_err(cause)?));
            }
        }
        Ok(Self { design, lanes })
    }

    /// Stages every affected lane's immutable part before acceptance.
    pub(super) fn stage(&self, prior: &Head, command: &Command, work: &mut Work) -> Result<Stored> {
        check(command)?;
        let slot = prior.slot.checked_add(1).ok_or(Failure::Limit)?;
        let guard = digest(&encode(&(prior, command))?);
        match self.design {
            Design::Complete => Ok(Stored::Complete {
                prior: prior.clone(),
                command: command.clone(),
            }),
            Design::Detached => self.detached(prior, command, guard, work),
            Design::Participant => self.participant(prior, command, slot, guard, work),
        }
    }

    /// Verifies every referenced object and rebinds the exact prior and next.
    pub(super) fn resolve(
        &self,
        prior: &Head,
        next: &Head,
        stored: &Stored,
        work: &mut Work,
    ) -> Result<Command> {
        if arm(stored) != self.design {
            return Err(Failure::Corrupt);
        }
        let command = match stored {
            Stored::Staged { .. } => return Err(Failure::Corrupt),
            Stored::Complete {
                prior: bound,
                command,
            } => {
                if bound != prior {
                    return Err(Failure::Corrupt);
                }
                command.clone()
            }
            Stored::Detached(record) => {
                if record.prior != *prior {
                    return Err(Failure::Corrupt);
                }
                self.detached_command(record, work)?
            }
            Stored::Participant(record) => {
                if record.prior != *prior {
                    return Err(Failure::Corrupt);
                }
                self.participant_command(record, work)?
            }
        };
        check(&command)?;
        if prior.advance(&command)? != *next {
            return Err(Failure::Corrupt);
        }
        Ok(command)
    }

    fn detached(
        &self,
        prior: &Head,
        command: &Command,
        guard: String,
        work: &mut Work,
    ) -> Result<Stored> {
        let request = &command.request;
        let (body, lanes) = match &request.action {
            Action::Update(writes) => {
                let mut slots = Vec::with_capacity(writes.len());
                let mut parts: [Vec<Option<String>>; LANES] = [Vec::new(), Vec::new()];
                for write in writes {
                    let lane = lane_of(write.key);
                    slots.push(Slot {
                        lane: u8::from(write.key >= 128),
                        at: parts[lane].len() as u32,
                        key: write.key,
                        time: write.time,
                        tag: Tag::of(&write.edit),
                    });
                    parts[lane].push(payload(&write.edit).map(str::to_owned));
                }
                let mut objects = Vec::new();
                for (lane, values) in parts.iter().enumerate() {
                    if values.is_empty() {
                        continue;
                    }
                    let text = encode(&Fragment {
                        guard: guard.clone(),
                        lane: lane as u8,
                        values: values.clone(),
                    })?;
                    objects.push((lane, values.len() as u32, text));
                }
                (Body::Writes(slots), self.stage_objects(objects, work)?)
            }
            action => (Body::Control(action.clone()), [None, None]),
        };
        Ok(Stored::Detached(Detached {
            prior: prior.clone(),
            guard,
            id: request.id,
            actor: command.actor,
            base: request.base.clone(),
            body,
            lanes,
        }))
    }

    fn participant(
        &self,
        prior: &Head,
        command: &Command,
        slot: u64,
        guard: String,
        work: &mut Work,
    ) -> Result<Stored> {
        let request = &command.request;
        let mut objects = Vec::new();
        let total = match &request.action {
            Action::Update(writes) => {
                let mut lanes: [Vec<Entry>; LANES] = [Vec::new(), Vec::new()];
                for (ordinal, write) in writes.iter().enumerate() {
                    let lane = lane_of(write.key);
                    lanes[lane].push(Entry {
                        ord: ordinal as u32,
                        key: write.key,
                        time: write.time,
                        tag: Tag::of(&write.edit),
                        value: payload(&write.edit).map(str::to_owned),
                    });
                }
                for (lane, entries) in lanes.iter().enumerate() {
                    if entries.is_empty() {
                        continue;
                    }
                    let count = entries.len() as u32;
                    let text = encode(&Ticket {
                        lane: lane as u8,
                        guard: guard.clone(),
                        slot,
                        id: request.id,
                        actor: command.actor,
                        base: request.base.clone(),
                        count,
                        body: Body::Writes(entries.clone()),
                    })?;
                    objects.push((lane, count, text));
                }
                writes.len() as u32
            }
            action => {
                let text = encode(&Ticket {
                    lane: 1,
                    guard: guard.clone(),
                    slot,
                    id: request.id,
                    actor: command.actor,
                    base: request.base.clone(),
                    count: 0,
                    body: Body::Control(action.clone()),
                })?;
                objects.push((1, 0, text));
                0
            }
        };
        Ok(Stored::Participant(Participant {
            prior: prior.clone(),
            guard,
            total,
            lanes: self.stage_objects(objects, work)?,
        }))
    }

    fn stage_objects(
        &self,
        mut objects: Vec<(usize, u32, String)>,
        work: &mut Work,
    ) -> Result<[Option<Ref>; LANES]> {
        let mut refs = [None, None];
        for (lane, count, text) in &objects {
            work.body_bytes += text.len() as u64;
            refs[*lane] = Some(Ref {
                key: digest(text),
                count: *count,
            });
        }
        work.staged += objects.len() as u64;
        match objects.len() {
            0 => {}
            1 => {
                let (lane, _, text) = objects.pop().ok_or(Failure::Invalid)?;
                self.put(lane, text)?;
            }
            2 => {
                let mut pending = objects.into_iter();
                let left = pending.next().ok_or(Failure::Invalid)?;
                let right = pending.next().ok_or(Failure::Invalid)?;
                thread::scope(|scope| {
                    let far = scope.spawn(|| self.put(right.0, right.2));
                    let near = self.put(left.0, left.2);
                    far.join().map_err(|_| Failure::Unavailable)??;
                    near
                })?;
            }
            _ => return Err(Failure::Limit),
        }
        Ok(refs)
    }

    fn put(&self, lane: usize, object: String) -> Result<()> {
        let mut owner = self.owner(lane)?.lock().map_err(|_| Failure::Corrupt)?;
        owner
            .handle(Call::Put {
                epoch: EPOCH,
                objects: vec![object],
            })
            .map_err(cause)?;
        Ok(())
    }

    fn fetch(&self, lane: usize, key: &str, work: &mut Work) -> Result<String> {
        let mut owner = self.owner(lane)?.lock().map_err(|_| Failure::Corrupt)?;
        work.fetched += 1;
        let text = owner
            .handle(Call::Get {
                key: key.to_owned(),
            })
            .map_err(cause)?;
        if digest(&text) != key {
            return Err(Failure::Corrupt);
        }
        Ok(text)
    }

    fn owner(&self, lane: usize) -> Result<&Mutex<Owner>> {
        self.lanes
            .get(lane)
            .and_then(Option::as_ref)
            .ok_or(Failure::Corrupt)
    }
}

fn arm(stored: &Stored) -> Design {
    match stored {
        Stored::Complete { .. } | Stored::Staged { .. } => Design::Complete,
        Stored::Detached(_) => Design::Detached,
        Stored::Participant(_) => Design::Participant,
    }
}

fn lane_of(key: u8) -> usize {
    usize::from(key >= 128)
}

fn cause(error: Refusal) -> Failure {
    match error {
        Refusal::Stale => Failure::Stale,
        Refusal::Unavailable => Failure::Unavailable,
        Refusal::Corrupt => Failure::Corrupt,
    }
}

/// Stored text of every value-bearing edit; `Edit::text` omits deletions.
fn payload(edit: &Edit) -> Option<&str> {
    match edit {
        Edit::Put(text) | Edit::Restore(text) | Edit::Delete(text) => Some(text),
        Edit::Denied | Edit::Erased => None,
    }
}

fn check(command: &Command) -> Result<()> {
    let Action::Update(writes) = &command.request.action else {
        return Ok(());
    };
    if !(1..=MAX_WRITES).contains(&writes.len()) {
        return Err(Failure::Limit);
    }
    let mut keys = BTreeSet::new();
    for write in writes {
        if write.key == RESERVED_KEY || !keys.insert(write.key) {
            return Err(Failure::Invalid);
        }
        if matches!(&write.edit, Edit::Denied | Edit::Erased) {
            return Err(Failure::Invalid);
        }
        if payload(&write.edit).is_some_and(|text| text.len() > MAX_VALUE) {
            return Err(Failure::Limit);
        }
    }
    Ok(())
}
