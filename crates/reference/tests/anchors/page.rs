//! Immutable bucket pages and bounded per-bucket temporal lookup.
//!
//! Every version of a bucket is one page holding the complete sorted cell map.
//! Pages link to the previous rank and, when it is a strict improvement, one
//! rank `r & (r - 1)` shortcut. Taking a shortcut only when it still lies at or
//! after the cut skips only pages that cannot be newer than the answer.
//!
//! With a u64 rank there are at most 64 bits. The predecessor walk visits at
//! most `sum(1..=64)` ranks plus the starting page, so `MAX_WALK` bounds it by
//! `O(log^2 rank)` and refuses a malformed chain that tries to walk longer.

use qoredb_goals::canonical::{is_sha256, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[path = "page/codec.rs"]
mod codec;
#[cfg(test)]
#[path = "page/tests.rs"]
mod tests;

const MAGIC: &[u8; 4] = b"QBP1";
const PAGE_LIMIT: usize = 16 * 1024;
const MAX_WALK: usize = 64 * (64 + 1);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Link {
    pub height: u64,
    pub attempt: u64,
    pub slot: u16,
    pub digest: String,
    pub rank: u64,
    pub through: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Page {
    height: u64,
    attempt: u64,
    slot: u16,
    rank: u64,
    through: u64,
    prev: Option<Link>,
    shortcut: Option<Link>,
    cells: BTreeMap<String, String>,
}

impl Page {
    fn matches(&self, link: &Link) -> bool {
        self.height == link.height
            && self.attempt == link.attempt
            && self.slot == link.slot
            && self.rank == link.rank
            && self.through == link.through
    }
}

pub(super) fn prepare(
    height: u64,
    attempt: u64,
    slot: u16,
    through: u64,
    prior: Option<Link>,
    updates: &BTreeMap<String, String>,
    mut fetch: impl FnMut(&Link) -> Result<Vec<u8>, String>,
) -> Result<(Link, Vec<u8>), String> {
    if updates.is_empty() {
        return Err("empty update batch".into());
    }
    let (rank, mut cells, prev, shortcut) = match prior {
        None => (1, BTreeMap::new(), None, None),
        Some(prior) => {
            if prior.slot != slot {
                return Err("stale identity".into());
            }
            let page = load(&prior, &mut fetch)?;
            if height < prior.height {
                return Err("stale identity".into());
            }
            if attempt == prior.attempt {
                return Err("duplicate attempt".into());
            }
            if through <= prior.through {
                return Err("through must increase".into());
            }
            let rank = prior
                .rank
                .checked_add(1)
                .ok_or_else(|| "rank overflow".to_string())?;
            let target = rank & (rank - 1);
            let shortcut = if target > 0 && target != prior.rank {
                Some(locate(&prior, &page, target, &mut fetch)?)
            } else {
                None
            };
            (rank, page.cells.clone(), Some(prior), shortcut)
        }
    };
    for (key, value) in updates {
        cells.insert(key.clone(), value.clone());
    }
    let page = Page {
        height,
        attempt,
        slot,
        rank,
        through,
        prev,
        shortcut,
        cells,
    };
    let bytes = codec::encode(&page)?;
    let link = Link {
        height,
        attempt,
        slot,
        digest: sha256_hex(&bytes),
        rank,
        through,
    };
    Ok((link, bytes))
}

pub(super) fn at(
    start: &Link,
    cut: u64,
    mut fetch: impl FnMut(&Link) -> Result<Vec<u8>, String>,
) -> Result<BTreeMap<String, String>, String> {
    let mut link = start.clone();
    let mut page = load(&link, &mut fetch)?;
    let mut steps = 0usize;
    loop {
        if link.through <= cut {
            return Ok(page.cells);
        }
        let jump = page
            .shortcut
            .as_ref()
            .filter(|shortcut| shortcut.through >= cut)
            .cloned();
        let next = match jump {
            Some(shortcut) => shortcut,
            None => match &page.prev {
                Some(prev) => prev.clone(),
                None => return Ok(BTreeMap::new()),
            },
        };
        if next.slot != link.slot
            || next.rank >= link.rank
            || next.through >= link.through
            || next.height > link.height
            || next.attempt == link.attempt
        {
            return Err("monotone chain violated".into());
        }
        steps += 1;
        if steps > MAX_WALK {
            return Err("walk bound exceeded".into());
        }
        page = load(&next, &mut fetch)?;
        link = next;
    }
}

fn locate<F: FnMut(&Link) -> Result<Vec<u8>, String>>(
    from: &Link,
    page: &Page,
    target: u64,
    fetch: &mut F,
) -> Result<Link, String> {
    let mut link = from.clone();
    let mut page = page.clone();
    let mut steps = 0usize;
    while link.rank > target {
        steps += 1;
        if steps > MAX_WALK {
            return Err("walk bound exceeded".into());
        }
        let skip = page
            .shortcut
            .as_ref()
            .filter(|shortcut| shortcut.rank >= target)
            .cloned();
        let next = match skip {
            Some(shortcut) => shortcut,
            None => page
                .prev
                .clone()
                .ok_or_else(|| "lost prior link".to_string())?,
        };
        if next.rank < target || next.rank >= link.rank {
            return Err("malformed rank".into());
        }
        if next.rank == target {
            return Ok(next);
        }
        page = load(&next, fetch)?;
        link = next;
    }
    Err("malformed rank".into())
}

fn load<F: FnMut(&Link) -> Result<Vec<u8>, String>>(
    link: &Link,
    fetch: &mut F,
) -> Result<Page, String> {
    let bytes = fetch(link)?;
    if bytes.len() > PAGE_LIMIT {
        return Err("page exceeds 16 KiB".into());
    }
    if !is_sha256(&link.digest) || sha256_hex(&bytes) != link.digest {
        return Err("mismatch digest".into());
    }
    let page = codec::decode(&bytes)?;
    if !page.matches(link) {
        return Err("stale identity".into());
    }
    Ok(page)
}

fn validate_page(page: &Page) -> Result<(), String> {
    if page.rank == 0 || page.cells.is_empty() {
        return Err("malformed page".into());
    }
    if page.rank == 1 {
        if page.prev.is_some() || page.shortcut.is_some() {
            return Err("malformed founding page".into());
        }
        return Ok(());
    }
    let prev = page
        .prev
        .as_ref()
        .ok_or_else(|| "lost prior link".to_string())?;
    if prev.rank.checked_add(1) != Some(page.rank) {
        return Err("malformed rank".into());
    }
    check_older(prev, page)?;
    let target = page.rank & (page.rank - 1);
    let expected = target > 0 && target != prev.rank;
    match (&page.shortcut, expected) {
        (None, false) => Ok(()),
        (Some(shortcut), true) => {
            if shortcut.rank != target || shortcut.rank >= prev.rank {
                return Err("malformed shortcut".into());
            }
            check_older(shortcut, page)
        }
        _ => Err("malformed shortcut".into()),
    }
}

fn check_older(link: &Link, page: &Page) -> Result<(), String> {
    if link.slot != page.slot || link.height > page.height {
        return Err("stale identity".into());
    }
    if link.attempt == page.attempt {
        return Err("duplicate attempt".into());
    }
    if link.rank >= page.rank {
        return Err("rank not monotone".into());
    }
    if link.through >= page.through {
        return Err("time not monotone".into());
    }
    if !is_sha256(&link.digest) {
        return Err("malformed digest".into());
    }
    Ok(())
}
