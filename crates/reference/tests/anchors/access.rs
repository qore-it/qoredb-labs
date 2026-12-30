//! No active-site set, selected page map, or owner tail retained by the reader.
use super::{
    disk::*,
    page::{self, Link},
};
use std::{cell::Cell, collections::BTreeMap, path::Path};

pub(super) type Values = BTreeMap<String, String>;
pub(super) type Updates = BTreeMap<u16, (u64, Values)>;

// In-process stand-in for a fresh authenticated barrier, not derived
// by the two reopened files and not proof of a real election.
pub(super) struct Authority {
    pub domain: [u8; 16],
    pub committed: [u8; 32],
    pub generation: Cell<u64>,
    pub allowed: Cell<bool>,
}

pub(super) struct Mount<'a> {
    authority: &'a Authority,
    generation: u64,
    cut: Cut,
    pub sites: [Site; 2],
}

fn latest_cut(sites: &[Site; 2]) -> Result<Cut> {
    let left = sites[0].selected()?;
    let right = sites[1].selected()?;
    if left.height == right.height && left != right {
        return Err("split selection".into());
    }
    Ok(if left.height >= right.height {
        left
    } else {
        right
    })
}

impl<'a> Mount<'a> {
    pub fn open(dir: &Path, ids: [usize; 2], authority: &'a Authority) -> Result<Self> {
        if ids[0] >= 3 || ids[1] >= 3 || ids[0] == ids[1] || !authority.allowed.get() {
            return Err("invalid or denied pair".into());
        }
        let [a, b] = ids.map(|i| Site::open(dir, i, authority.domain, false));
        let sites = [a?, b?];
        let cut = latest_cut(&sites)?;
        if cut.binding(&authority.domain) != authority.committed {
            return Err("unconfirmed cut".into());
        }
        Ok(Self {
            authority,
            generation: authority.generation.get(),
            cut,
            sites,
        })
    }

    fn check(&self, work: &mut Reads) -> Result<()> {
        if !self.authority.allowed.get() || self.authority.generation.get() != self.generation {
            return Err("expired grant".into());
        }
        // Two mutable cells cannot preserve an arbitrary old head. Start
        // from the current root even when answering a historical pin.
        work.seals += 2;
        if latest_cut(&self.sites)? != self.cut {
            return Err("reacquire selection".into());
        }
        Ok(())
    }

    pub fn read(&self, slot: u16, through: u64, work: &mut Reads) -> Result<Values> {
        self.check(work)?;
        let sites = [&self.sites[0], &self.sites[1]];
        let root = latest(sites, &self.cut, slot, work)?;
        let values = match root {
            None => Values::new(),
            Some(link) => page::at(&link, through, |want| fetch(sites, want, work))?,
        };
        self.check(work)?;
        Ok(values)
    }
}

fn latest(sites: [&Site; 2], cut: &Cut, slot: u16, work: &mut Reads) -> Result<Option<Link>> {
    let a = sites[0].latest(cut, slot, work)?.map(|(_, l)| l);
    let b = sites[1].latest(cut, slot, work)?.map(|(_, l)| l);
    match (a, b) {
        (Some(a), Some(b)) if a.height == b.height && a != b => {
            Err("two pages at the same height".into())
        }
        (Some(a), Some(b)) => Ok(Some(if a.height >= b.height { a } else { b })),
        (a, b) => Ok(a.or(b)),
    }
}

fn fetch(sites: [&Site; 2], want: &Link, work: &mut Reads) -> Result<Vec<u8>> {
    sites[0]
        .body(want, work)
        .or_else(|_| sites[1].body(want, work))
}

pub(super) struct Writer {
    pub sites: Vec<Site>,
    pub cut: Cut,
    attempt: u64,
    limit: u64,
    pub work: Reads,
    pub bytes: usize,
    pub staged: usize,
    pub abandoned: usize,
    pub largest_page: usize,
}

pub(super) struct Draft {
    pub next: Cut,
    pub pages: Vec<(Link, Vec<u8>)>,
}

impl Writer {
    const TERM_SPAN: u64 = 8192;

    pub fn new(dir: &Path, domain: [u8; 16]) -> Self {
        let sites = (0..3)
            .map(|i| Site::open(dir, i, domain, true).unwrap())
            .collect();
        Self::install(sites, Cut::default(), 0)
    }

    fn install(sites: Vec<Site>, cut: Cut, start: u64) -> Self {
        Self {
            sites,
            cut,
            attempt: start,
            limit: start + Self::TERM_SPAN,
            work: Reads::default(),
            bytes: 0,
            staged: 0,
            abandoned: 0,
            largest_page: 0,
        }
    }

    // Authority must supply a never-used term even if a previous writer
    // never selected anything. The selected frontier alone cannot do this.
    pub fn resume(dir: &Path, ids: [usize; 2], gate: &Authority, term: u64) -> Result<Self> {
        let start = term.checked_mul(Self::TERM_SPAN).ok_or("term overflow")?;
        if term == 0 || start > 1_000_000 - Self::TERM_SPAN {
            return Err("bad term".into());
        }
        let mount = Mount::open(dir, ids, gate)?;
        if mount.cut.attempt > start {
            return Err("stale term".into());
        }
        let mut sites = mount.sites;
        for site in &mut sites {
            site.file = std::fs::OpenOptions::new()
                .write(true)
                .read(true)
                .open(dir.join(site.id.to_string()))
                .map_err(|e| e.to_string())?;
        }
        if latest_cut(&sites)? != mount.cut {
            return Err("selection changed".into());
        }
        // This guards against reusing a crashed writer's namespace;
        // excluding concurrent writers still requires an outside fence.
        for site in &sites {
            if site.promised()? >= term {
                return Err("reused term".into());
            }
        }
        for site in &sites {
            site.promise(term)?;
        }
        Ok(Self::install(sites.into(), mount.cut, start))
    }

    pub fn forget_abandoned_names_for_control(&mut self) {
        self.attempt = self.cut.attempt;
    }

    pub fn barrier(&self) -> Authority {
        let domain = self.sites[0].domain;
        Authority {
            domain,
            committed: self.cut.binding(&domain),
            generation: Cell::new(1),
            allowed: Cell::new(true),
        }
    }

    pub fn prepare(&mut self, pair: [usize; 2], updates: &Updates) -> Result<Draft> {
        if updates.is_empty() || pair[0] == pair[1] || pair.iter().any(|&i| i >= self.sites.len()) {
            return Err("empty or duplicate".into());
        }
        if self.attempt >= self.limit {
            return Err("attempt space exhausted".into());
        }
        self.attempt += 1;
        let sites = pair.map(|i| &self.sites[i]);
        let mut next = self.cut;
        next.height += 1;
        next.attempt = self.attempt;
        next.pair = 0;
        for site in sites {
            next.ranks[site.id] += 1;
            next.pair |= 1 << site.id;
        }
        let mut pages = vec![];
        for (&slot, (through, items)) in updates {
            let prior = latest(sites, &self.cut, slot, &mut self.work)?;
            let page = page::prepare(
                next.height,
                next.attempt,
                slot,
                *through,
                prior,
                items,
                |want| fetch(sites, want, &mut self.work),
            )?;
            pages.push(page);
        }
        let links = pages.iter().map(|(link, _)| link).collect::<Vec<_>>();
        let encoded = serde_json::to_vec(&(self.cut.binding(&sites[0].domain), links)).unwrap();
        use sha2::{Digest, Sha256};
        next.selection = Sha256::digest(encoded).into();
        Ok(Draft { next, pages })
    }

    pub fn stage(&mut self, id: usize, draft: &Draft) -> Result<()> {
        for (link, bytes) in &draft.pages {
            self.sites[id].reserve(&self.cut, link, bytes, &mut self.work)?;
            self.staged += 1;
            self.largest_page = self.largest_page.max(bytes.len());
            self.bytes += bytes.len() + 4 + 80;
        }
        self.sites[id].close_draft(&self.cut, draft.next.attempt)?;
        self.bytes += 64;
        Ok(())
    }

    // Compare the new pages with the previous selected contents plus
    // the supplied transaction, not just with checksums from preparation.
    pub fn inspect(&mut self, draft: &Draft, updates: &Updates) -> Result<()> {
        let pair: Vec<_> = self
            .sites
            .iter()
            .filter(|s| draft.next.pair & (1 << s.id) != 0)
            .collect();
        if pair.len() != 2 || draft.pages.len() != updates.len() {
            return Err("incomplete group".into());
        }
        let sites = [pair[0], pair[1]];
        for ((expected, _), (&slot, (through, items))) in draft.pages.iter().zip(updates) {
            let prior = latest(sites, &self.cut, slot, &mut self.work)?;
            let mut exact = if let Some(root) = prior {
                page::at(&root, u64::MAX, |link| fetch(sites, link, &mut self.work))?
            } else {
                Values::new()
            };
            exact.extend(items.clone());
            for site in sites {
                let (_, link) = site
                    .latest(&draft.next, slot, &mut self.work)?
                    .ok_or("missing reserved page")?;
                if &link != expected || link.through != *through {
                    return Err("bad binding".into());
                }
                let actual = page::at(&link, *through, |p| site.body(p, &mut self.work))?;
                if actual != exact {
                    return Err("incomplete contents".into());
                }
            }
        }
        Ok(())
    }

    pub fn commit(&mut self, pair: [usize; 2], updates: &Updates) -> Result<()> {
        let draft = self.prepare(pair, updates)?;
        for id in pair {
            self.stage(id, &draft)?;
        }
        self.inspect(&draft, updates)?;
        // The oracle already executed this transaction. These local seals
        // model the result of a genuine selection; sync is not consensus.
        for id in pair {
            self.sites[id].seal(draft.next)?;
            self.bytes += 128;
        }
        self.cut = draft.next;
        Ok(())
    }
}
