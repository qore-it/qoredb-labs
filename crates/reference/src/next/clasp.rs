//! Test-only projection on generated Paired stores, never an engine option.
use super::{
    Error, MAX_PACK, Result,
    catalog::{EventRef, Session},
    guard::Predecessor,
    read::Located,
};
use qoredb::{Version, VersionId};

mod challenge;
mod semantics;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Mode {
    #[default]
    Original,
    Wide,
    Covered,
}

pub(super) fn stamp(mode: Mode, event: &Version) -> Result<Option<u32>> {
    if mode == Mode::Original || event.operation.is_deleted() {
        return Ok(None);
    }
    let bytes = serde_json::to_vec(event)?.len();
    Ok(Some(
        bytes
            .try_into()
            .map_err(|_| Error::Limit("version charge"))?,
    ))
}

pub(super) fn check(at: EventRef, event: &Version) -> Result<()> {
    if at.live_bytes.is_some() && at.live_bytes != stamp(Mode::Wide, event)? {
        return Err(Error::Corrupt("guard stamp mismatch"));
    }
    Ok(())
}

pub(super) fn covered(
    session: &mut Session<'_>,
    found: &Located<'_>,
) -> Result<Option<(Predecessor, usize)>> {
    let at = found.at;
    let Some(bytes) = at.live_bytes else {
        return Ok(None);
    };
    if session.disk.clasp != Mode::Covered {
        return Ok(None);
    }
    if bytes == 0
        || bytes as usize > MAX_PACK
        || at.position == 0
        || at.position > session.head.positions
        || usize::from(at.ordinal) >= qoredb::MAX_MUTATIONS
    {
        return Err(Error::Corrupt("invalid live guard stamp"));
    }
    if let Some(capture) = &mut session.disk.capture {
        capture.covered_positions.push(at.position);
    }
    let id = VersionId {
        transaction: found.sequence,
        ordinal: at.ordinal,
    };
    Ok(Some((
        Predecessor {
            id,
            deleted: false,
            prior_live: None,
        },
        bytes as usize,
    )))
}
