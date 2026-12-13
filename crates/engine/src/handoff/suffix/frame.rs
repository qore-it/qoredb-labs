//! Frame validation for one replicated Batch publish position.

use crate::handoff::{Design, Fault, ROOT, Result, Seal, State, encode};
use crate::{Mutation, Operation, VersionId};

use super::{DOCUMENTS, ID, SEAL, VERSION};

/// The one trailing control record every real publish ends with.
pub(super) fn split(request: &crate::CommitRequest) -> Result<(&Mutation, &[Mutation])> {
    let (root, list) = request.mutations.split_last().ok_or(Fault::Invalid)?;
    if root.entity != ROOT
        || list.iter().any(|entry| entry.entity == ROOT)
        || root.event_time.is_some()
        || !matches!(root.operation, Operation::Put { .. })
        || list
            .iter()
            .any(|entry| !matches!(entry.operation, Operation::Put { .. }))
    {
        return Err(Fault::Invalid);
    }
    Ok((root, list))
}

pub(super) fn checkpoint(id: &str) -> Result<u64> {
    let digits = id.strip_prefix(super::PUBLISH).ok_or(Fault::Invalid)?;
    let value: u64 = digits.parse().map_err(|_| Fault::Invalid)?;
    if value == 0 || value.to_string() != digits {
        return Err(Fault::Invalid);
    }
    Ok(value)
}

pub(super) fn root_state(root: &Mutation) -> Result<State> {
    let text = root.operation.payload().ok_or(Fault::Invalid)?;
    let state: State = serde_json::from_str(text).map_err(|_| Fault::Invalid)?;
    if encode(&state)? != text {
        return Err(Fault::Invalid);
    }
    Ok(state)
}

/// A new position is one publish at most; a checkpoint without a position may
/// not rewrite the commitment. Returns the advance seen against a held row.
pub(super) fn advance(previous: Option<&State>, state: &State) -> Result<Option<u64>> {
    let Some(previous) = previous else {
        return Ok(None);
    };
    if state.pin.epoch != previous.pin.epoch {
        return Err(Fault::Scope);
    }
    let step = state
        .pin
        .through
        .checked_sub(previous.pin.through)
        .ok_or(Fault::Invalid)?;
    if step > 1 || (step == 0 && state.pin.commitment != previous.pin.commitment) {
        return Err(Fault::Invalid);
    }
    Ok(Some(step))
}

/// The catalog entries, seal and request index one real publish carries. A
/// checkpoint with no entries moves nothing; any other publish moves one
/// position and writes exactly one seal and one request index.
pub(super) fn catalog(
    list: &[Mutation],
    slot: u64,
    state: &State,
    previous: Option<&State>,
    step: Option<u64>,
) -> Result<()> {
    if list.is_empty() {
        return if step == Some(1) {
            Err(Fault::Invalid)
        } else {
            Ok(())
        };
    }
    let (mut seal, mut id) = (None, None);
    for entry in list {
        let name = entry.entity.as_str();
        if name.is_empty() || name.len() > crate::MAX_ID_BYTES {
            return Err(Fault::Invalid);
        }
        if name.starts_with(VERSION) {
            version_name(name)?;
            if entry.event_time.is_none() {
                return Err(Fault::Invalid);
            }
            version_id(entry, slot)?;
            continue;
        }
        if entry.event_time.is_some() {
            return Err(Fault::Invalid);
        }
        if let Some(rest) = name.strip_prefix(SEAL) {
            let found = parse::<Seal>(entry)?;
            if number(rest)? != slot || seal.replace(found).is_some() {
                return Err(Fault::Invalid);
            }
        } else if let Some(rest) = name.strip_prefix(ID) {
            let value = entry.operation.payload().ok_or(Fault::Invalid)?.to_owned();
            if id.replace((number(rest)?, value)).is_some() {
                return Err(Fault::Invalid);
            }
        } else if !value_name(name) {
            return Err(Fault::Invalid);
        }
    }
    let seal = seal.ok_or(Fault::Invalid)?;
    check_seal(&seal, state, previous)?;
    let (key, value) = id.ok_or(Fault::Invalid)?;
    if value != state.pin.group.to_string()
        || !matches!(seal.ordered.as_deref(),Some([ticket]) if ticket.id==key && ticket.slot==0)
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn check_seal(seal: &Seal, state: &State, previous: Option<&State>) -> Result<()> {
    if seal.domain != state.pin.domain {
        return Err(Fault::Scope);
    }
    let ghost = previous.is_some_and(|previous| seal.previous != previous.pin.commitment);
    if ghost
        || seal.arm != Design::Batch
        || seal.epoch != state.pin.epoch
        || seal.epoch == 0
        || seal.group != state.pin.group
        || seal.first != seal.group
        || seal.count != 1
        || seal.previous_left >= seal.group
        || seal.commitment != state.pin.commitment
    {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn version_name(name: &str) -> Result<()> {
    let rest = name.strip_prefix(VERSION).ok_or(Fault::Invalid)?;
    let (text, digits) = rest.split_once('/').ok_or(Fault::Invalid)?;
    let branch: u32 = text.parse().map_err(|_| Fault::Invalid)?;
    let key: u8 = digits.parse().map_err(|_| Fault::Invalid)?;
    if branch.to_string() != text || key.to_string() != digits {
        return Err(Fault::Invalid);
    }
    Ok(())
}

fn version_id(entry: &Mutation, slot: u64) -> Result<VersionId> {
    let id: VersionId = parse(entry).map_err(|_| Fault::Corrupt)?;
    if id.transaction != slot || u32::from(id.ordinal) >= u32::from(DOCUMENTS) {
        return Err(Fault::Corrupt);
    }
    Ok(id)
}

fn number(text: &str) -> Result<u64> {
    let value: u64 = text.parse().map_err(|_| Fault::Invalid)?;
    if value.to_string() != text {
        return Err(Fault::Invalid);
    }
    Ok(value)
}

fn value_name(name: &str) -> bool {
    if let Some(rest) = name.strip_prefix("block/") {
        let mut parts = rest.split('/');
        return matches!(
            (parts.next(), parts.next(), parts.next(), parts.next()),
            (Some(branch), Some(tile), Some(kind), None)
                if branch.parse::<u32>().is_ok()
                    && tile.parse::<u8>().is_ok()
                    && matches!(kind, "base" | "delta")
        );
    }
    if let Some(rest) = name.strip_prefix("anchor/") {
        return rest.parse::<u32>().is_ok();
    }
    if let Some(rest) = name.strip_prefix("directory/") {
        return rest.parse::<u32>().is_ok();
    }
    if let Some(rest) = name.strip_prefix("branches/v1/") {
        return matches!(rest, "profile" | "policy" | "installed");
    }
    if let Some(rest) = name.strip_prefix("branches/tx/v1/outcome/") {
        return rest.parse::<u64>().is_ok();
    }
    false
}

/// A pending version index must name the logical slot it rides in.
pub(super) fn check_version(key: &str, text: &str, slot: u64) -> Result<()> {
    if !key.starts_with(VERSION) {
        return Ok(());
    }
    let id: VersionId = serde_json::from_str(text).map_err(|_| Fault::Corrupt)?;
    if id.transaction != slot || u32::from(id.ordinal) >= u32::from(DOCUMENTS) {
        return Err(Fault::Corrupt);
    }
    Ok(())
}

pub(super) fn payload<U: serde::de::DeserializeOwned>(
    version: Option<crate::Version>,
) -> Result<Option<U>> {
    match version {
        None => Ok(None),
        Some(version) => match version.operation {
            Operation::Put { payload } => serde_json::from_str(&payload)
                .map(Some)
                .map_err(|_| Fault::Corrupt),
            _ => Err(Fault::Corrupt),
        },
    }
}

pub(super) fn payload_of<U: serde::de::DeserializeOwned>(
    entry: &Mutation,
    key: &str,
    slot: u64,
) -> Result<U> {
    let text = entry.operation.payload().ok_or(Fault::Corrupt)?;
    check_version(key, text, slot)?;
    serde_json::from_str(text).map_err(|_| Fault::Corrupt)
}

fn parse<U: serde::de::DeserializeOwned>(entry: &Mutation) -> Result<U> {
    serde_json::from_str(entry.operation.payload().ok_or(Fault::Invalid)?)
        .map_err(|_| Fault::Invalid)
}
