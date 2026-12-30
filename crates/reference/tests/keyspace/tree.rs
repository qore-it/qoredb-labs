//! Path-copy tree. Only the root and the short protected tail are
//! supplied on open. Keys include the branch tag; the root fixes scope.
use super::{
    media::{Device, Result, digest},
    packing::Receipt,
    sector::Page,
};

pub type Key = [u8; 8];
const ENTRY: usize = 48;
const FAN: usize = 10;
pub fn key(r: &Receipt) -> Key {
    r[..8].try_into().unwrap()
}
pub fn position(r: &Receipt) -> u64 {
    u64::from_le_bytes(r[119..127].try_into().unwrap())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Link {
    low: Key,
    pub at: u64,
    pub hash: [u8; 32],
}
impl Link {
    pub fn encode(self, out: &mut [u8]) {
        out[..8].copy_from_slice(&self.low);
        out[8..16].copy_from_slice(&self.at.to_le_bytes());
        out[16..ENTRY].copy_from_slice(&self.hash);
    }
    pub fn decode(raw: &[u8]) -> Self {
        Self {
            low: raw[..8].try_into().unwrap(),
            at: u64::from_le_bytes(raw[8..16].try_into().unwrap()),
            hash: raw[16..ENTRY].try_into().unwrap(),
        }
    }
}

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub struct Tree {
    pub through: u64,
    pub height: u8,
    pub top: Option<Link>,
}
struct Path {
    parents: Vec<(Vec<Link>, usize)>,
    retired: Vec<u64>,
    leaf: Vec<Receipt>,
}

fn ordered(keys: impl Iterator<Item = Key>, low: Key) -> Result<()> {
    let mut previous = None;
    for k in keys {
        if !matches!(k[0], 1 | 2) || previous.map_or(k != low, |p| p >= k) {
            return Err("invalid order");
        }
        previous = Some(k);
    }
    previous.ok_or("empty selected page")?;
    Ok(())
}

impl Tree {
    fn path(&self, target: Key, media: &mut Device<'_>) -> Result<Path> {
        let mut path = Path {
            parents: vec![],
            retired: vec![],
            leaf: vec![],
        };
        let Some(mut link) = self.top else {
            return if self.through == 0 && self.height == 0 {
                Ok(path)
            } else {
                Err("lost root")
            };
        };
        for level in (1..=self.height).rev() {
            let page = media.read(link.at, link.hash)?;
            path.retired.push(link.at);
            if level == 1 {
                let mut empty = false;
                for row in page.as_chunks::<128>().0 {
                    if *row == [0; 128] {
                        empty = true;
                        continue;
                    }
                    if empty || !(1..=self.through).contains(&position(row)) {
                        return Err("bad leaf");
                    }
                    path.leaf.push(*row);
                }
                ordered(path.leaf.iter().map(key), link.low)?;
                return Ok(path);
            }
            let n = page[1] as usize;
            if page[0] != level || !(2..=FAN).contains(&n) {
                return Err("invalid level");
            }
            let entries = page[2..2 + n * ENTRY]
                .as_chunks::<ENTRY>()
                .0
                .iter()
                .map(|bytes| Link::decode(bytes))
                .collect::<Vec<_>>();
            ordered(entries.iter().map(|r| r.low), link.low)?;
            let i = entries
                .partition_point(|r| r.low <= target)
                .saturating_sub(1);
            link = entries[i];
            path.parents.push((entries, i));
        }
        Err("zero height")
    }
    pub fn find(&self, target: Key, media: &mut Device<'_>) -> Result<Option<Receipt>> {
        Ok(self
            .path(target, media)?
            .leaf
            .into_iter()
            .find(|r| key(r) == target))
    }
}

pub struct Batch {
    pub selected: Tree,
    pub pages: Vec<Page>,
    pub leaves: usize,
    pub retired: Vec<u64>,
}

fn divide<T>(rows: &[T], capacity: usize) -> std::slice::Chunks<'_, T> {
    let width = if rows.len() > capacity {
        rows.len().div_ceil(2)
    } else {
        capacity
    };
    rows.chunks(width)
}

impl Tree {
    pub fn extend(&self, row: Receipt, base: u64, media: &mut Device<'_>) -> Result<Batch> {
        let through = self.through.checked_add(1).ok_or("position overflow")?;
        if position(&row) != through || !matches!(row[0], 1 | 2) {
            return Err("decision gap");
        }
        let Path {
            parents,
            mut leaf,
            retired,
        } = self.path(key(&row), media)?;
        let i = leaf
            .binary_search_by_key(&key(&row), key)
            .err()
            .ok_or("duplicate request")?;
        leaf.insert(i, row);
        let mut pages = vec![];
        let mut append = |low, page: Page| -> Result<Link> {
            let at = base
                .checked_add(pages.len() as u64)
                .ok_or("address overflow")?;
            let link = Link {
                low,
                at,
                hash: digest(&page),
            };
            pages.push(page);
            Ok(link)
        };
        let mut changed = vec![];
        for group in divide(&leaf, 4) {
            let mut page = [0; 512];
            page.as_chunks_mut::<128>().0[..group.len()].copy_from_slice(group);
            changed.push(append(key(&group[0]), page)?);
        }
        let leaves = changed.len();
        let mut height = 1u8;
        let mut ancestors = parents.into_iter().rev();
        loop {
            let entries = if let Some((mut entries, i)) = ancestors.next() {
                entries.splice(i..=i, changed);
                entries
            } else if changed.len() > 1 {
                changed
            } else {
                break;
            };
            height = height.checked_add(1).ok_or("height overflow")?;
            changed = vec![];
            for group in divide(&entries, FAN) {
                let mut page = [0; 512];
                page[0] = height;
                page[1] = group.len() as u8;
                for (entry, out) in group.iter().zip(page[2..].as_chunks_mut::<ENTRY>().0) {
                    entry.encode(out);
                }
                changed.push(append(group[0].low, page)?);
            }
        }
        Ok(Batch {
            selected: Tree {
                through,
                height,
                top: changed.pop(),
            },
            pages,
            leaves,
            retired,
        })
    }
}
