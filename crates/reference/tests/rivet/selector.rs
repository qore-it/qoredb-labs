//! Bounded checked root selector, tape addressing and admission cap.
use super::format::{
    CORRECTION_BYTES, CORRECTION_SLOTS, CorrectionDesc, Endpoint, FRONT, Front, LINK_BYTES, Link,
    MAX_CORRECTIONS, MAX_PAGES, MAX_POSITIONS, MAX_TAPE_SECTORS, PAGE, PageDesc, ROOT_MAGIC,
    Result, SLOTS, TAPE_BYTES, TAPE_SECTOR, domain, half, need,
};

pub fn tape_span(position: u64) -> Result<std::ops::Range<usize>> {
    need(position != 0 && position <= MAX_POSITIONS, "tape position")?;
    let end = usize::try_from(position)
        .map_err(|_| "tape overflow")?
        .checked_mul(TAPE_BYTES)
        .ok_or("tape overflow")?;
    Ok((end - TAPE_BYTES)..end)
}

pub fn tape_sector_count(coverage: u64) -> Result<usize> {
    need(coverage <= MAX_POSITIONS, "coverage cap")?;
    let bytes = usize::try_from(coverage)
        .map_err(|_| "coverage")?
        .checked_mul(TAPE_BYTES)
        .ok_or("coverage overflow")?;
    Ok(bytes.div_ceil(TAPE_SECTOR))
}

pub fn admit_positions(covered: u64, cut: u64, offer: u64) -> Result<u64> {
    let pending = cut.checked_sub(covered).ok_or("coverage")?;
    let total = pending.checked_add(offer).ok_or("admission overflow")?;
    need(total <= FRONT as u64, "ninth")?;
    Ok(total)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Root {
    pub domain: [u8; 32],
    pub epoch: u64,
    pub prev: [u8; 32],
    pub page_cap: u8,
    pub augment_budget: u16,
    pub through: u64,
    pub front: Vec<Front>,
    pub tape: Vec<Link>,
    pub pages: Vec<PageDesc>,
    pub corrections: Vec<CorrectionDesc>,
}

impl Root {
    pub fn empty(page_cap: u8, augment_budget: u16) -> Result<Self> {
        let root = Self {
            domain: domain(),
            epoch: 0,
            prev: [0; 32],
            page_cap,
            augment_budget,
            through: 0,
            front: Vec::new(),
            tape: Vec::new(),
            pages: Vec::new(),
            corrections: Vec::new(),
        };
        root.check()?;
        Ok(root)
    }

    pub fn coverage(&self) -> u64 {
        self.through + self.front.len() as u64
    }

    pub fn check(&self) -> Result<()> {
        need(self.domain == domain(), "root domain")?;
        need((1..=SLOTS as u8).contains(&self.page_cap), "page cap")?;
        need((1..=64).contains(&self.augment_budget), "augment budget")?;
        need(self.through <= MAX_POSITIONS, "through cap")?;
        need(self.front.len() <= FRONT, "front too large")?;
        need(self.coverage() <= MAX_POSITIONS, "coverage cap")?;
        for (index, front) in self.front.iter().enumerate() {
            need(
                front.position == self.through + index as u64 + 1,
                "front order",
            )?;
            need(front.scope == front.tape.scope, "front scope")?;
            need(
                front.tape.chosen == half(&front.name, front.tape.side())?,
                "front chosen",
            )?;
        }
        need(
            self.tape.len() == tape_sector_count(self.coverage())?,
            "tape cut",
        )?;
        need(self.tape.len() <= MAX_TAPE_SECTORS, "tape cap")?;
        for link in &self.tape {
            need(link.bytes == TAPE_SECTOR as u32, "tape link")?;
        }
        need(self.pages.len() <= MAX_PAGES, "page cap")?;
        let slots: u64 = self.pages.iter().map(|p| u64::from(p.count)).sum();
        need(slots == self.coverage(), "membership cut")?;
        let linked = self.tape.len() + self.pages.len() + self.corrections.len();
        let files = super::plan::referenced(self);
        need(files.len() == linked && !files.contains(&0), "alias")?;
        for window in self.pages.windows(2) {
            need(window[0].owner < window[1].owner, "page order")?;
        }
        for page in &self.pages {
            need(
                page.count >= 1 && page.count <= self.page_cap && page.count <= SLOTS as u8,
                "page count",
            )?;
            need(
                matches!(page.owner.scope, 1 | 2) && page.owner.side <= 1,
                "page owner",
            )?;
            need(
                page.token != 0 && page.link.bytes == PAGE as u32,
                "page link",
            )?;
        }
        need(self.corrections.len() <= MAX_CORRECTIONS, "correction cap")?;
        for window in self.corrections.windows(2) {
            need(window[0].sector < window[1].sector, "correction order")?;
        }
        for corr in &self.corrections {
            need(
                corr.sector < self.coverage().div_ceil(CORRECTION_SLOTS as u64),
                "correction sector",
            )?;
            need(
                corr.link.bytes == CORRECTION_BYTES as u32,
                "correction link",
            )?;
        }
        Ok(())
    }

    pub fn encode(&self) -> Result<Vec<u8>> {
        self.check()?;
        let mut out = Vec::new();
        out.extend_from_slice(ROOT_MAGIC);
        out.extend_from_slice(&self.domain);
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&self.prev);
        out.push(self.page_cap);
        out.extend_from_slice(&self.augment_budget.to_le_bytes());
        out.extend_from_slice(&self.through.to_le_bytes());
        out.push(self.front.len() as u8);
        for front in &self.front {
            out.extend_from_slice(&front.encode());
        }
        out.extend_from_slice(&(self.tape.len() as u16).to_le_bytes());
        for link in &self.tape {
            out.extend_from_slice(&link.encode());
        }
        out.extend_from_slice(&(self.pages.len() as u16).to_le_bytes());
        for page in &self.pages {
            out.extend_from_slice(&page.encode());
        }
        out.extend_from_slice(&(self.corrections.len() as u16).to_le_bytes());
        for corr in &self.corrections {
            out.extend_from_slice(&corr.encode());
        }
        Ok(out)
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        let mut at = 0usize;
        let take = |at: &mut usize, n: usize| -> Result<&[u8]> {
            let end = at.checked_add(n).ok_or("root width")?;
            let out = raw.get(*at..end).ok_or("root width")?;
            *at = end;
            Ok(out)
        };
        need(take(&mut at, 8)? == ROOT_MAGIC, "root magic")?;
        let domain: [u8; 32] = take(&mut at, 32)?.try_into().unwrap();
        let epoch = u64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap());
        let prev: [u8; 32] = take(&mut at, 32)?.try_into().unwrap();
        let page_cap = take(&mut at, 1)?[0];
        let augment_budget = u16::from_le_bytes(take(&mut at, 2)?.try_into().unwrap());
        let through = u64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap());
        let front_len = usize::from(take(&mut at, 1)?[0]);
        need(front_len <= FRONT, "front len")?;
        let mut front = Vec::with_capacity(front_len);
        for _ in 0..front_len {
            front.push(Front::decode(take(&mut at, 113)?)?);
        }
        let tape_len = usize::from(u16::from_le_bytes(take(&mut at, 2)?.try_into().unwrap()));
        need(tape_len <= MAX_TAPE_SECTORS, "tape len")?;
        let mut tape = Vec::with_capacity(tape_len);
        for _ in 0..tape_len {
            tape.push(Link::decode(take(&mut at, LINK_BYTES)?)?);
        }
        let page_len = usize::from(u16::from_le_bytes(take(&mut at, 2)?.try_into().unwrap()));
        need(page_len <= MAX_PAGES, "page len")?;
        let mut pages = Vec::with_capacity(page_len);
        for _ in 0..page_len {
            pages.push(PageDesc::decode(take(&mut at, 60)?)?);
        }
        let corr_len = usize::from(u16::from_le_bytes(take(&mut at, 2)?.try_into().unwrap()));
        need(corr_len <= MAX_CORRECTIONS, "correction len")?;
        let mut corrections = Vec::with_capacity(corr_len);
        for _ in 0..corr_len {
            corrections.push(CorrectionDesc::decode(take(&mut at, 48)?)?);
        }
        need(at == raw.len(), "root trailing")?;
        let root = Self {
            domain,
            epoch,
            prev,
            page_cap,
            augment_budget,
            through,
            front,
            tape,
            pages,
            corrections,
        };
        root.check()?;
        Ok(root)
    }

    pub fn page(&self, owner: Endpoint) -> Option<PageDesc> {
        self.pages
            .binary_search_by_key(&owner, |page| page.owner)
            .ok()
            .map(|index| self.pages[index])
    }

    pub fn correction(&self, sector: u64) -> Option<CorrectionDesc> {
        self.corrections
            .binary_search_by_key(&sector, |corr| corr.sector)
            .ok()
            .map(|index| self.corrections[index])
    }
}
