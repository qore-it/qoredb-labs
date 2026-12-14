use super::{Band, Plan};
use crate::splice::Seal;
use serde::Serialize;

struct Tree {
    seal: Seal,
    children: Option<Box<[Self; 2]>>,
}

impl Tree {
    fn build(bytes: &[u8], bands: &mut &[Band], depth: u32, at: u32) -> Result<Self, String> {
        let first = bands.first().ok_or("missing field")?;
        if first.at != at || first.depth < depth || first.depth > 16 || first.len == 0 {
            return Err("unordered or invalid binary partition".into());
        }
        if first.depth == depth {
            let end = at.checked_add(first.len).ok_or("field overflow")?;
            let data = bytes.get(at as usize..end as usize).ok_or("short row")?;
            *bands = &bands[1..];
            return Ok(Self {
                seal: Seal::leaf(data),
                children: None,
            });
        }
        let a = Self::build(bytes, bands, depth + 1, at)?;
        let b = Self::build(bytes, bands, depth + 1, at + a.seal.len)?;
        Ok(Self {
            seal: a.seal.join(b.seal),
            children: Some(Box::new([a, b])),
        })
    }

    fn path(&self, pos: u32, out: &mut Vec<(bool, Seal)>) {
        if let Some(children) = &self.children {
            let [a, b] = children.as_ref();
            if pos < a.seal.len {
                a.path(pos, out);
                out.push((true, b.seal));
            } else {
                b.path(pos - a.seal.len, out);
                out.push((false, a.seal));
            }
        }
    }
}

fn restore(bytes: &[u8], path: &[(bool, Seal)]) -> Seal {
    path.iter().fold(Seal::leaf(bytes), |s, &(left, other)| {
        if left { s.join(other) } else { other.join(s) }
    })
}

fn rows(seals: &[Seal]) -> Seal {
    if let [s] = seals {
        return *s;
    }
    let (a, b) = seals.split_at(seals.len() / 2);
    rows(a).join(rows(b))
}

#[derive(Serialize)]
pub struct Exercise {
    pub position: u32,
    pub opened: u64,
    pub proof: u64,
    pub before: Seal,
    pub after: Seal,
    pub changed_bytes_rejected: bool,
    pub corrupt_sibling_rejected: Option<bool>,
}

/// Check a common-column edit, then rebuild each complete row independently.
pub fn exercise(
    p: &Plan,
    bands: &[Band],
    base: &[u8],
    pos: u32,
    literals: &[u8],
) -> Result<Exercise, String> {
    p.validate().map_err(|e| e.to_string())?;
    if base.len() != (p.records * p.row_bytes) as usize
        || pos >= p.row_bytes
        || literals.len() != p.records as usize
    {
        return Err("invalid column or table".into());
    }
    let band = bands
        .iter()
        .find(|b| b.at <= pos && pos - b.at < b.len)
        .ok_or("uncovered column")?;
    if bands
        .iter()
        .any(|b| b.depth > p.max_depth || *b != p.band(b.at, b.len, b.depth))
    {
        return Err("wrong field price".into());
    }
    let mut old = vec![];
    let mut new = vec![];
    let mut opened = 0;
    let mut proof = 0;
    let mut result = base.to_vec();
    for (row, &literal) in result.chunks_exact_mut(p.row_bytes as usize).zip(literals) {
        let mut schema = bands;
        let tree = Tree::build(row, &mut schema, 0, 0)?;
        if !schema.is_empty() || tree.seal.len != p.row_bytes {
            return Err("incomplete table".into());
        }
        let mut path = vec![];
        tree.path(pos, &mut path);
        let mut data = row[band.at as usize..(band.at + band.len) as usize].to_vec();
        if path.len() != band.depth as usize || restore(&data, &path) != tree.seal {
            return Err("invalid opening".into());
        }
        opened += data.len() as u64;
        proof += 4 + data.len() as u64 + 48 * path.len() as u64;
        data[0] ^= 1;
        if restore(&data, &path) == tree.seal {
            return Err("changed byte was accepted".into());
        }
        data[0] ^= 1;
        if !path.is_empty() {
            path[0].1.count ^= 1;
            if restore(&data, &path) == tree.seal {
                return Err("changed sibling was accepted".into());
            }
            path[0].1.count ^= 1;
        }
        data[(pos - band.at) as usize] = literal;
        row[pos as usize] = literal;
        let next = restore(&data, &path);
        if Tree::build(row, &mut &bands[..], 0, 0)?.seal != next {
            return Err("field rebuild disagrees".into());
        }
        old.push(tree.seal);
        new.push(next);
    }
    let before = rows(&old);
    let after = rows(&new);
    let scan = |b: &[u8]| b.windows(3).filter(|w| *w == b"aba").count() as u32;
    if before.count != scan(base) || after.count != scan(&result) || proof != band.proof_bytes {
        return Err("field coverage or proof accounting changed".into());
    }
    Ok(Exercise {
        position: pos,
        opened,
        proof,
        before,
        after,
        changed_bytes_rejected: true,
        corrupt_sibling_rejected: (band.depth != 0).then_some(true),
    })
}
