//! Private test layout. Bare positions still use the checked order tree.
use super::{
    Blob, Decision, Encoding, Engine, Error, Head, IndexLayout, Lane, Layout, MAX_GROUP, MAX_PACK,
    PackInfo, Placement, Result,
    catalog::{self, Changes, EventRef, Session},
    packs::Address,
    tree,
};
use serde::{Deserialize, Serialize};
use std::fmt::Write;
use std::path::Path;

mod challenges;
mod history;
pub(super) mod radix;

const BAD: Error = Error::Corrupt("invalid Eyelet reference");
const CAP: usize = 4;
const ORDER_BYTES: usize = 45;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) enum Mode {
    Original,
    Compact,
    Wide,
    Direct,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Route {
    mode: Mode,
    through: u64,
    moved: Vec<u64>,
}

#[derive(Default)]
pub(super) struct Trace {
    pub positions: Vec<u64>,
    pub order_reads: Vec<usize>,
    pub order_writes: Vec<u64>,
    pub direct: Vec<u64>,
    pub diverted: u64,
}

pub(super) fn create(root: &Path, mode: Mode) -> Result<Engine> {
    let route = (mode != Mode::Original).then_some(Route {
        mode,
        through: 0,
        moved: vec![],
    });
    Engine::create_inner(Layout::local(root), IndexLayout::Paired, route)
}

impl Route {
    pub(super) fn validate(&self, head: &Head) -> Result<()> {
        if self.mode == Mode::Original
            || head.index != IndexLayout::Paired
            || self.moved.len() > CAP
            || self.through > head.positions
            || self
                .moved
                .iter()
                .any(|&v| v <= self.through || v > head.positions)
            || self.moved.windows(2).any(|w| w[0] >= w[1])
            || (self.mode == Mode::Compact && (self.through != 0 || !self.moved.is_empty()))
        {
            return Err(BAD);
        }
        Ok(())
    }

    fn excepted(&self, first: u64) -> bool {
        first <= self.through || self.moved.binary_search(&first).is_ok()
    }

    pub(super) fn divert(&mut self, first: u64) {
        if self.mode == Mode::Compact || first <= self.through {
            return;
        }
        if let Err(i) = self.moved.binary_search(&first) {
            self.moved.insert(i, first);
            if self.moved.len() > CAP {
                // Invalidate a superset. Never make an old location direct again.
                self.through = self.moved.remove(0);
            }
        }
    }

    pub(super) fn decode_event(&self, raw: &[u8]) -> Result<(EventRef, Option<Address>)> {
        let (header, extra) = raw.split_at_checked(10).ok_or(BAD)?;
        let position = u64::from_le_bytes(header[..8].try_into().unwrap());
        let ordinal = u16::from_le_bytes(header[8..].try_into().unwrap());
        if position == 0 || usize::from(ordinal) >= qoredb::MAX_MUTATIONS {
            return Err(BAD);
        }
        let event = EventRef {
            position,
            ordinal,
            live_bytes: None,
        };
        if self.mode == Mode::Compact {
            return if extra.is_empty() {
                Ok((event, None))
            } else {
                Err(BAD)
            };
        }
        let mut data: [u8; ORDER_BYTES] = extra.try_into().map_err(|_| BAD)?;
        let back = data[0] >> 5;
        data[0] &= 31;
        let first = position.checked_sub(u64::from(back)).ok_or(BAD)?;
        let origin = order(first, &data)?;
        if origin.info.placement != Placement::Hot
            || origin.info.encoding != Encoding::Json
            || back >= origin.info.decisions
        {
            return Err(BAD);
        }
        Ok((event, Some(origin)))
    }

    fn reconcile(&self, birth: &Address, current: &Address) -> Result<()> {
        if birth.info.first != current.info.first
            || birth.info.decisions != current.info.decisions
            || birth.logical != current.logical
            || birth.primary.revision > current.primary.revision
            || (!self.excepted(birth.info.first) && birth != current)
        {
            return Err(BAD);
        }
        Ok(())
    }
}

fn put_digest(out: &mut Vec<u8>, digest: &str) -> Result<()> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    for pair in digest.as_bytes().as_chunks::<2>().0 {
        let text = std::str::from_utf8(pair).map_err(|_| BAD)?;
        out.push(u8::from_str_radix(text, 16).map_err(|_| BAD)?);
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in bytes {
        write!(out, "{b:02x}").unwrap();
    }
    out
}

// One pack staged first, with copy IDs 0 and 1. No guessed addresses
// for other writers: require an exact round trip before publication.
pub(super) fn encode(a: &Address) -> Result<Vec<u8>> {
    let mut raw = Vec::with_capacity(ORDER_BYTES + 32);
    let count = a.info.decisions.checked_sub(1).ok_or(BAD)?;
    raw.push(
        count
            | (u8::from(a.info.placement == Placement::Online) << 3)
            | (u8::from(a.info.encoding == Encoding::Framed) << 4),
    );
    raw.extend(a.primary.revision.to_le_bytes());
    raw.extend(
        u32::try_from(a.primary.bytes)
            .map_err(|_| BAD)?
            .to_le_bytes(),
    );
    put_digest(&mut raw, &a.primary.digest)?;
    if a.info.encoding == Encoding::Framed {
        put_digest(&mut raw, &a.logical)?;
    }
    if order(a.info.first, &raw)? != *a {
        return Err(BAD);
    }
    Ok(raw)
}

pub(super) fn order(first: u64, raw: &[u8]) -> Result<Address> {
    let (data, tail) = raw.split_at_checked(ORDER_BYTES).ok_or(BAD)?;
    let flags = data[0];
    let decisions = 1 + (flags & 7);
    let revision = u64::from_le_bytes(data[1..9].try_into().unwrap());
    let bytes = u64::from(u32::from_le_bytes(data[9..13].try_into().unwrap()));
    if flags >> 5 != 0
        || revision == 0
        || first == 0
        || usize::from(decisions) > MAX_GROUP
        || first.checked_add(u64::from(decisions) - 1).is_none()
        || !(1..=MAX_PACK as u64).contains(&bytes)
    {
        return Err(BAD);
    }
    let digest = hex(&data[13..]);
    let (encoding, logical) = match (flags & 16, tail.len()) {
        (0, 0) => (Encoding::Json, digest.clone()),
        (16, 32) => (Encoding::Framed, hex(tail)),
        _ => return Err(BAD),
    };
    let (placement, lane) = if flags & 8 != 0 {
        (Placement::Online, Lane::Online)
    } else {
        (Placement::Hot, Lane::Hot)
    };
    let primary = Blob {
        lane,
        revision,
        id: 0,
        bytes,
        digest,
    };
    let replica = Blob {
        lane: Lane::Replica,
        id: 1,
        ..primary.clone()
    };
    Ok(Address {
        info: PackInfo {
            first,
            decisions,
            encoding,
            placement,
            bytes_per_copy: bytes,
        },
        primary,
        replica,
        logical,
    })
}

pub(super) fn bind(
    head: &Head,
    rows: &[Decision],
    birth: &Address,
    state: &mut Changes,
) -> Result<()> {
    let route = head.eyelet.as_ref().ok_or(BAD)?;
    let pin = encode(birth)?;
    for (back, row) in rows.iter().enumerate() {
        if birth.info.first.checked_add(back as u64) != Some(row.position) {
            return Err(BAD);
        }
        for e in &row.events {
            let key = catalog::event(&row.branch, &e.entity, e.id.transaction);
            let value = state.get_mut(&key).ok_or(BAD)?;
            let at: EventRef = serde_json::from_slice(value)?;
            if at.position != row.position || at.ordinal != e.id.ordinal || at.live_bytes.is_some()
            {
                return Err(BAD);
            }
            value.clear();
            value.extend(at.position.to_le_bytes());
            value.extend(at.ordinal.to_le_bytes());
            if route.mode != Mode::Compact {
                value.extend(&pin);
                value[10] |= (back as u8) << 5;
            }
            let (decoded, origin) = route.decode_event(value)?;
            if decoded.position != at.position
                || decoded.ordinal != at.ordinal
                || origin.as_ref().is_some_and(|a| a != birth)
            {
                return Err(BAD);
            }
        }
    }
    Ok(())
}

impl Session<'_> {
    pub(super) fn routed_decision(&mut self, position: u64, birth: Address) -> Result<Decision> {
        let first = birth.info.first;
        let origin = self.checked_address(first, position, birth)?;
        let route = self.head.eyelet.as_ref().ok_or(BAD)?;
        let direct = route.mode == Mode::Direct && !route.excepted(first);
        let selected = if direct {
            if let Some(c) = &mut self.disk.capture {
                c.eyelet.direct.push(position);
            }
            origin
        } else {
            if let Some(c) = &mut self.disk.capture {
                c.eyelet.diverted += 1;
            }
            let current = self.address(position)?;
            self.head
                .eyelet
                .as_ref()
                .ok_or(BAD)?
                .reconcile(&origin, &current)?;
            current
        };
        let mut rows = self.load(&selected)?;
        Ok(rows.swap_remove((position - first) as usize))
    }

    pub(super) fn audit_eyelet(
        &mut self,
        key: &[u8],
        current: &Address,
        position: u64,
        ordinal: u16,
    ) -> Result<()> {
        let root = self.head.state.clone();
        let raw = tree::get(self, &root, key)?.ok_or(BAD)?;
        let route = self.head.eyelet.as_ref().ok_or(BAD)?;
        let (at, birth) = route.decode_event(&raw)?;
        if at.position != position || at.ordinal != ordinal {
            return Err(BAD);
        }
        if let Some(origin) = birth {
            route.reconcile(&origin, current)?;
        }
        Ok(())
    }
}
