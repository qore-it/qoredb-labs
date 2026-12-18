//! A single, externally selected generation. Expose only committed versions.
use super::*;
use crate::handoff::branches::Document;
use std::fs;

pub struct Selection<'a> {
    pub domain: StoreId,
    pub epoch: u64,
    pub root_sha256: &'a str,
    pub first: usize,
    pub positions: usize,
}

pub struct Scan {
    pub documents: Vec<Document>,
    pub checked_pages: [u64; 6],
    pub missing_pages: u64,
    pub root_bytes: u64,
}

impl Selection<'_> {
    fn bind(&self, root: &[u8]) -> Result<Seal> {
        require(self.epoch > 0 && hash(root) == self.root_sha256 && root.len() >= 90)?;
        let layout = match root[32] {
            0 => Layout::Dense,
            1 => Layout::Aligned,
            2 => Layout::Slack,
            _ => return Err(Failure::Corrupt),
        };
        let k = usize::from(root[33]);
        let size =
            |at: usize| u32::from_le_bytes(root[at..at + 4].try_into().expect("header")) as usize;
        let positions = size(42);
        let writes = size(46);
        let meta = size(50);
        let bytes = size(54);
        require(
            (1..=4).contains(&k)
                && self.positions == positions
                && (WIDTH..=1536).contains(&positions)
                && positions.is_multiple_of(WIDTH)
                && self.first.is_multiple_of(WIDTH)
                && self.first <= 65536 - positions
                && writes <= 4 * positions
                && (1..=8 << 20).contains(&bytes)
                && bytes.is_multiple_of(PAGE)
                && meta <= bytes
                && layout.pages(writes) * PAGE <= bytes,
        )?;
        let seal = Seal {
            domain: self.domain,
            layout,
            epoch: self.epoch,
            k,
            first: self.first,
            positions,
            writes,
            meta,
            bytes,
            rows: root[58..90].try_into().expect("header"),
            digest: sum(root),
        };
        require(root.starts_with(&seal.header()))?;
        Ok(seal)
    }

    /// The root digest and exact scope come from the caller's checked history.
    pub fn scan(&self, dir: &Path, missing: u8) -> Result<Scan> {
        if missing.count_ones() > 2 {
            return Err(Failure::Unavailable);
        }
        let role = (0..3)
            .find(|i| missing & (1 << i) == 0)
            .ok_or(Failure::Unavailable)?;
        let path = dir.join(format!("{role}.root"));
        let len = fs::symlink_metadata(&path)
            .map_err(|_| Failure::Unavailable)?
            .len();
        require((90..=1 << 20).contains(&len))?;
        let (_, _, root) = mount::custody::checked(&path, len as usize)?;
        let seal = self.bind(&root)?;
        let (archive, raw) = Archive::open_checked(dir, &seal, missing, &root)?;
        let rows: Vec<Row> = serde_json::from_slice(&raw).map_err(|_| Failure::Corrupt)?;
        let documents = archive.checked_rows(&rows)?;
        let mut checked_pages = [0; 6];
        let mut missing_pages = 0;
        for (i, n) in checked_pages.iter_mut().enumerate().take(seal.k + 2) {
            if missing & (1 << i) == 0 {
                *n = seal.stripes() as u64;
            } else {
                missing_pages += seal.stripes() as u64;
            }
        }
        Ok(Scan {
            documents,
            checked_pages,
            missing_pages,
            root_bytes: len,
        })
    }
}
