//! Checked historical windows. The catalog comes from the current authority.
pub mod bundle;
pub mod canopy;
pub mod family;
pub mod route;
pub mod temporal;
#[cfg(test)]
mod tests;
mod wire;

use crate::edge_space::{GUARD, WINDOW};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub const BYTES: usize = 100000;
pub const PAGES: usize = BYTES.div_ceil(WINDOW);
pub const VIEWS: usize = 9;
pub const ENTRY: usize = 64;
pub type Result<T> = std::result::Result<T, String>;
type Hash = [u8; 32];

pub fn digest(domain: &[u8], parts: &[&[u8]]) -> Hash {
    let mut h = Sha256::new();
    h.update(b"qoredb-edge/v1\0");
    h.update(domain);
    for data in parts {
        h.update((data.len() as u64).to_le_bytes());
        h.update(data);
    }
    h.finalize().into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Grant {
    pub tenant: u32,
    pub object: u32,
    pub branch: u32,
    pub version: u32,
    pub cohort: u32,
    pub generation: u32,
    pub epoch: u32,
    pub order: u32,
    pub revoked: bool,
}

impl Grant {
    pub fn fixture(view: usize, cohort: u32) -> Self {
        Self {
            tenant: 7,
            object: 23,
            branch: 50 + view as u32,
            version: view as u32,
            cohort,
            generation: 3,
            epoch: 4,
            order: 101 + view as u32,
            revoked: false,
        }
    }
    fn wire(&self) -> [u8; 32] {
        let mut context = [0u8; 32];
        for (dst, v) in context.as_chunks_mut::<4>().0.iter_mut().zip([
            self.tenant,
            self.object,
            self.branch,
            self.version,
            self.cohort,
            self.generation,
            self.epoch,
            self.order,
        ]) {
            *dst = v.to_le_bytes();
        }
        context
    }
    fn authenticate(&self, catalog: &[u8], kind: u32) -> Result<(usize, usize)> {
        if self.revoked {
            return Err("withdrawn grant".into());
        }
        if catalog.len() != ENTRY
            || wire::word(catalog, 0) != kind
            || wire::word(catalog, 4) != self.version
            || wire::word(catalog, 8) != self.epoch
            || wire::word(catalog, 12) != self.generation
            || wire::word(catalog, 16) != self.cohort
            || wire::word(catalog, 20) != self.order
        {
            return Err("wrong or stale catalog entry".into());
        }
        Ok((
            wire::word(catalog, 24) as usize,
            wire::word(catalog, 28) as usize,
        ))
    }
    fn entry(&self, kind: u32, start: usize, ticket: &[u8]) -> [u8; ENTRY] {
        let mut data = [0; ENTRY];
        for (dst, v) in data[..32].as_chunks_mut::<4>().0.iter_mut().zip([
            kind,
            self.version,
            self.epoch,
            self.generation,
            self.cohort,
            self.order,
            start as u32,
            ticket.len() as u32,
        ]) {
            *dst = v.to_le_bytes();
        }
        let hash = digest(b"locator", &[&self.wire(), &data[..32], ticket]);
        data[32..].copy_from_slice(&hash);
        data
    }
    fn check(&self, catalog: &[u8], kind: u32, ticket: &[u8]) -> Result<()> {
        let (start, len) = self.authenticate(catalog, kind)?;
        if len != ticket.len() || self.entry(kind, start, ticket) != catalog {
            return Err("locator or scope changed".into());
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Files {
    pub records: Vec<u8>,
    pub directory: Vec<u8>,
    pub catalog: Vec<u8>,
    last_cohort: Option<u32>,
}

impl Files {
    fn new() -> Self {
        Self {
            records: vec![],
            directory: vec![],
            catalog: vec![0; VIEWS * ENTRY],
            last_cohort: None,
        }
    }
    fn locator(&mut self, grant: Grant, kind: u32, ticket: &[u8]) {
        if self.last_cohort.is_some_and(|c| c != grant.cohort) {
            self.finish();
        }
        self.last_cohort = Some(grant.cohort);
        let slot = grant.version as usize * ENTRY;
        self.catalog[slot..slot + ENTRY].copy_from_slice(&grant.entry(
            kind,
            self.directory.len(),
            ticket,
        ));
        self.directory.extend_from_slice(ticket);
    }
    fn finish(&mut self) {
        self.directory
            .resize(self.directory.len().next_multiple_of(WINDOW), 0);
    }
}

pub fn page_len(page: usize) -> Result<usize> {
    if page >= PAGES {
        return Err("invalid page".into());
    }
    Ok((BYTES - page * WINDOW).min(WINDOW))
}

pub fn count(bytes: &[u8]) -> u16 {
    bytes.windows(3).filter(|w| *w == b"aba").count() as u16
}

pub fn guard(position: usize, payload: &[u8]) -> [u8; GUARD] {
    let mut head = [0u8; GUARD];
    head[..8].copy_from_slice(&(position as u64).to_le_bytes());
    head[8..16].copy_from_slice(&(payload.len() as u64).to_le_bytes());
    let tag = digest(b"guard", &[&head[..32], payload]);
    head[32..].copy_from_slice(&tag);
    head
}

pub fn strip(position: usize, bytes: &[u8]) -> Result<&[u8]> {
    let Some((outer, inner)) = bytes.split_at_checked(GUARD) else {
        return Err("short outer guard".into());
    };
    if outer != guard(position, inner) {
        return Err("guard mismatch".into());
    }
    Ok(inner)
}

pub fn locate(grant: Grant, entry: &[u8], is_bundle: bool) -> Result<(usize, usize)> {
    let (start, len) =
        grant.authenticate(entry, if is_bundle { bundle::KIND } else { route::KIND })?;
    if len == 0 || len > 2 * BYTES {
        return Err("invalid locator length".into());
    }
    Ok((start, len))
}

/// Fixed One deployment used by the two-stripe recovery study.
pub fn recover_one(
    inner: &[u8],
    directory: &[u8],
    catalog: &[u8],
    view: usize,
    page: usize,
    revoked: bool,
) -> Result<Vec<u8>> {
    if view >= VIEWS
        || inner.len() != 4544
        || directory.len() != WINDOW
        || catalog.len() != VIEWS * ENTRY
    {
        return Err("wrong One placement".into());
    }
    let mut grant = Grant::fixture(view, 0);
    grant.revoked = revoked;
    let entry = &catalog[view * ENTRY..(view + 1) * ENTRY];
    let (offset, n) = locate(grant, entry, true)?;
    let ticket = directory.get(offset..offset + n).ok_or("missing locator")?;
    let loc = bundle::address(grant, entry, ticket, page)?;
    if loc.index != page || loc.width != 4608 {
        return Err("wrong repaired address".into());
    }
    bundle::read(grant, entry, ticket, page, inner)
}

pub struct Address {
    pub index: usize,
    pub width: usize,
}

pub fn address(
    bundle: bool,
    g: Grant,
    entry: &[u8],
    ticket: &[u8],
    page: usize,
) -> Result<Address> {
    if bundle {
        bundle::address(g, entry, ticket, page)
    } else {
        route::address(g, entry, ticket, page)
    }
}

pub fn answer(
    bundle: bool,
    g: Grant,
    entry: &[u8],
    ticket: &[u8],
    page: usize,
    guarded: &[u8],
) -> Result<Vec<u8>> {
    let loc = address(bundle, g, entry, ticket, page)?;
    if guarded.len() != loc.width {
        return Err("incorrect physical read length".into());
    }
    let bytes = strip(loc.index, guarded)?;
    if bundle {
        bundle::read(g, entry, ticket, page, bytes)
    } else {
        route::read(g, entry, ticket, page, bytes)
    }
}
