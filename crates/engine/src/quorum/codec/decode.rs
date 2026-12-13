//! Reassembly and verification of the immutable detachable arms.

use super::parts::{Body, Detached, Fragment, Participant, Ticket};
use super::{Bodies, Command, Failure, LANES, MAX_WRITES, Result, Work, encode, lane_of};
use crate::handoff::branches::{Action, Request, Write};
use crate::handoff::owner::digest;

impl Bodies {
    /// Detached: plan and identity in the ledger, values in lane parts only.
    pub(super) fn detached_command(&self, record: &Detached, work: &mut Work) -> Result<Command> {
        let action = match &record.body {
            Body::Control(action) => {
                if matches!(action, Action::Update(_)) {
                    return Err(Failure::Corrupt);
                }
                if record.lanes.iter().any(Option::is_some) {
                    return Err(Failure::Corrupt);
                }
                action.clone()
            }
            Body::Writes(slots) => {
                if slots.is_empty() {
                    return Err(Failure::Corrupt);
                }
                if slots.len() > MAX_WRITES {
                    return Err(Failure::Limit);
                }
                let mut counts = [0u32; LANES];
                for slot in slots {
                    let lane = usize::from(slot.lane);
                    if lane >= LANES || lane_of(slot.key) != lane || slot.at != counts[lane] {
                        return Err(Failure::Corrupt);
                    }
                    counts[lane] += 1;
                }
                let mut values: [Vec<Option<String>>; LANES] = [Vec::new(), Vec::new()];
                for (lane, (part, count)) in record.lanes.iter().zip(counts).enumerate() {
                    match (part, count) {
                        (None, 0) => {}
                        (Some(part), count) if count > 0 => {
                            if part.count != count {
                                return Err(Failure::Corrupt);
                            }
                            let text = self.fetch(lane, &part.key, work)?;
                            let fragment: Fragment =
                                serde_json::from_str(&text).map_err(|_| Failure::Corrupt)?;
                            if fragment.guard != record.guard
                                || usize::from(fragment.lane) != lane
                                || fragment.values.len() != count as usize
                            {
                                return Err(Failure::Corrupt);
                            }
                            values[lane] = fragment.values;
                        }
                        _ => return Err(Failure::Corrupt),
                    }
                }
                let mut writes = Vec::with_capacity(slots.len());
                for slot in slots {
                    let lane = usize::from(slot.lane);
                    let value = std::mem::take(&mut values[lane][slot.at as usize]);
                    writes.push(Write {
                        key: slot.key,
                        time: slot.time,
                        edit: slot.tag.edit(value)?,
                    });
                }
                Action::Update(writes)
            }
        };
        let command = Command {
            actor: record.actor,
            request: Request {
                id: record.id,
                base: record.base.clone(),
                action,
            },
        };
        if digest(&encode(&(&record.prior, &command))?) != record.guard {
            return Err(Failure::Corrupt);
        }
        Ok(command)
    }

    /// Participant: the ledger carries refs, tickets carry replicated evidence.
    pub(super) fn participant_command(
        &self,
        record: &Participant,
        work: &mut Work,
    ) -> Result<Command> {
        if record.total as usize > MAX_WRITES {
            return Err(Failure::Limit);
        }
        let slot = record.prior.slot.checked_add(1).ok_or(Failure::Limit)?;
        let mut tickets = Vec::new();
        for (lane, part) in record.lanes.iter().enumerate() {
            let Some(part) = part else {
                continue;
            };
            let text = self.fetch(lane, &part.key, work)?;
            let ticket: Ticket = serde_json::from_str(&text).map_err(|_| Failure::Corrupt)?;
            if usize::from(ticket.lane) != lane
                || ticket.guard != record.guard
                || ticket.slot != slot
                || ticket.count != part.count
            {
                return Err(Failure::Corrupt);
            }
            tickets.push((lane, ticket));
        }
        let Some(((first, head), _)) = tickets.split_first() else {
            return Err(Failure::Corrupt);
        };
        for (_, other) in tickets.iter() {
            if other.id != head.id || other.actor != head.actor || other.base != head.base {
                return Err(Failure::Corrupt);
            }
        }
        let action = match &head.body {
            Body::Control(action) => {
                if matches!(action, Action::Update(_)) {
                    return Err(Failure::Corrupt);
                }
                if tickets.len() != 1 || *first != 1 || record.total != 0 || head.count != 0 {
                    return Err(Failure::Corrupt);
                }
                action.clone()
            }
            Body::Writes(_) => {
                if record.total == 0 {
                    return Err(Failure::Corrupt);
                }
                let mut entries = Vec::new();
                let mut total = 0u32;
                for (lane, ticket) in &tickets {
                    let Body::Writes(list) = &ticket.body else {
                        return Err(Failure::Corrupt);
                    };
                    if list.len() != ticket.count as usize {
                        return Err(Failure::Corrupt);
                    }
                    for entry in list {
                        if lane_of(entry.key) != *lane {
                            return Err(Failure::Corrupt);
                        }
                        entries.push(entry.clone());
                    }
                    total = total.checked_add(ticket.count).ok_or(Failure::Limit)?;
                }
                if total != record.total || entries.len() != record.total as usize {
                    return Err(Failure::Corrupt);
                }
                entries.sort_by_key(|entry| entry.ord);
                let mut writes = Vec::with_capacity(entries.len());
                for (index, entry) in entries.iter().enumerate() {
                    if entry.ord as usize != index {
                        return Err(Failure::Corrupt);
                    }
                    writes.push(Write {
                        key: entry.key,
                        time: entry.time,
                        edit: entry.tag.edit(entry.value.clone())?,
                    });
                }
                Action::Update(writes)
            }
        };
        let command = Command {
            actor: head.actor,
            request: Request {
                id: head.id,
                base: head.base.clone(),
                action,
            },
        };
        if digest(&encode(&(&record.prior, &command))?) != record.guard {
            return Err(Failure::Corrupt);
        }
        Ok(command)
    }
}
