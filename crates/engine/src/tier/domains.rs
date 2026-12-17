//! Experimental media for a fixed catalog prefix, not a publication authority.
use super::*;
use crate::StoreId;
use std::time::Instant;

pub(crate) mod cells;
pub(crate) mod codec;
pub(crate) mod directory;
mod install;
mod layout;
mod read;
mod record;
mod repair;
pub use install::DomainBuild;
pub use layout::DomainLayout;
pub(crate) use layout::{Index, Unit};
pub use read::DomainIo;
pub use repair::DomainRepair;

const MAX_GROUPS: usize = 6;
const SLOTS: usize = 2 * MAX_GROUPS;
const SEAL: &str = "domain.json";

pub(crate) struct Media {
    pub index: Index,
    pub directory: Option<directory::Directory>,
    pub cells: Option<cells::Cells>,
    slots: Vec<Option<Tier>>,
    counters: Mutex<DomainIo>,
    pub repair: Mutex<()>,
}

impl Tier {
    pub(crate) fn domains(&self) -> Option<&Arc<Media>> {
        self.0.domains.as_ref()
    }

    pub(crate) fn bind_domains(
        root: &Path,
        dir: &Path,
        index: Index,
        directory: Option<directory::Directory>,
        lanes: Option<usize>,
    ) -> Result<Self> {
        let mut base = Tier::open(dir)?;
        base.check_root(root)?;
        let book = directory.as_ref().and_then(|d| d.book.as_deref());
        let seal = match lanes {
            Some(count) => cells::seal(
                &index,
                directory
                    .as_ref()
                    .ok_or(Error::Invalid("cells require enrollment"))?,
                count,
                book,
            )?,
            None => index.seal()?,
        };
        let f = base.named_file(SEAL, seal.len())?;
        let id = identity(&f)?;
        base.verified(Locator::new(&seal), &f)?;
        base.unchanged(SEAL, Some(id))?;
        let mut slots = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..2 * index.layout.groups {
            let path = dir.join(format!("slot-{i}"));
            match fs::symlink_metadata(&path) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => slots.push(None),
                result => {
                    let meta = result.storage()?;
                    if !meta.is_dir() || !seen.insert((meta.dev(), meta.ino())) {
                        return Err(Error::Corrupt("invalid domain slot directory"));
                    }
                    let tier = Tier::open(&path)?;
                    tier.check_root(root)?;
                    slots.push(Some(tier));
                }
            }
        }
        for pair in slots.as_chunks::<2>().0 {
            if pair[0].is_some() != pair[1].is_some() {
                return Err(Error::Invalid(
                    "domain prototype requires complete slot pairs",
                ));
            }
        }
        if slots.iter().filter(|s| s.is_none()).count() > 4 {
            return Err(Error::Corrupt("more than two domains unavailable"));
        }
        let cells = lanes
            .map(|n| cells::Cells::bind(root, &slots, n, book.map(|b| b.mode)))
            .transpose()?;
        Arc::make_mut(&mut base.0).domains = Some(Arc::new(Media {
            index,
            directory,
            cells,
            slots,
            counters: Mutex::default(),
            repair: Mutex::new(()),
        }));
        Ok(base)
    }
}

impl Media {
    pub fn missing(&self) -> u8 {
        self.slots
            .as_chunks::<2>()
            .0
            .iter()
            .enumerate()
            .fold(0, |mask, (i, pair)| {
                mask | (u8::from(pair[0].is_none()) << i)
            })
    }

    fn member(&self, slot: usize) -> Result<&Tier> {
        self.slots
            .get(slot)
            .and_then(Option::as_ref)
            .ok_or(Error::Invalid("missing required domain slot"))
    }

    pub fn check(&self) -> Result<()> {
        for slot in self.slots.iter().flatten() {
            slot.check_binding()?;
        }
        if let Some(cells) = &self.cells {
            cells.check()?;
        }
        Ok(())
    }

    pub fn io(&self) -> DomainIo {
        *self.counters.lock().unwrap_or_else(|e| e.into_inner())
    }
}
