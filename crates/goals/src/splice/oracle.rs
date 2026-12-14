//! Full-byte control. Derive reusable subtrees from a destination map, not a proof.
use super::{Edit, Seal};
use sha2::{Digest, Sha256};

fn measured(data: &[u8], pair: Option<(Seal, Seal)>) -> Seal {
    let mut hash = Sha256::new();
    if let Some((a, b)) = pair {
        hash.update(b"qoredb-splice/pair/v1\0");
        for child in [a, b] {
            hash.update(child.len.to_le_bytes());
            hash.update(child.count.to_le_bytes());
            hash.update(child.head);
            hash.update(child.tail);
            hash.update([0; 4]);
            hash.update(child.hash);
        }
    } else {
        hash.update(b"qoredb-splice/leaf/v1\0");
        hash.update(data);
    }
    let len = data.len() as u32;
    let count = (2..data.len())
        .filter(|&i| data[i - 2] == 97 && data[i - 1] == 98 && data[i] == 97)
        .count() as u32;
    let head = [data[0], data.get(1).copied().unwrap_or(0)];
    let tail = [
        if data.len() == 1 {
            0
        } else {
            data[data.len() - 2]
        },
        data[data.len() - 1],
    ];
    hash.update(len.to_le_bytes());
    hash.update(count.to_le_bytes());
    hash.update(head);
    hash.update(tail);
    hash.update([0; 4]);
    Seal {
        len,
        count,
        head,
        tail,
        hash: hash.finalize().into(),
    }
}

fn fold(data: &[u8], parts: &[(usize, Seal)]) -> Seal {
    if let [(_, s)] = parts {
        return *s;
    }
    let (lhs, rhs) = parts.split_at(parts.len() / 2);
    let a = fold(data, lhs);
    let b = fold(data, rhs);
    let start = lhs[0].0;
    measured(&data[start..start + (a.len + b.len) as usize], Some((a, b)))
}

fn copy_tree(data: &[u8], map: &[Option<usize>], page: usize, parts: &mut Vec<(usize, Seal)>) {
    if map.iter().all(Option::is_none) {
        return;
    }
    if let Some(at) = map[0]
        && map.iter().enumerate().all(|(i, &p)| p == Some(at + i))
    {
        let leaves = data
            .chunks(page)
            .enumerate()
            .map(|(i, c)| (i * page, measured(c, None)))
            .collect::<Vec<_>>();
        parts.push((at, fold(data, &leaves)));
    } else if data.len() > page {
        let mid = (data.len().div_ceil(page) / 2) * page;
        copy_tree(&data[..mid], &map[..mid], page, parts);
        copy_tree(&data[mid..], &map[mid..], page, parts);
    } else {
        let mut pos = 0;
        while pos < map.len() {
            let Some(dst) = map[pos] else {
                pos += 1;
                continue;
            };
            let start = pos;
            pos += 1;
            while pos < map.len() && map[pos] == Some(dst + pos - start) {
                pos += 1;
            }
            parts.push((dst, measured(&data[start..pos], None)));
        }
    }
}

pub fn reference(base: &[u8], page: u32, edits: &[Edit]) -> Result<(Vec<u8>, Seal), String> {
    if base.is_empty()
        || base.len() > super::cover::MAX_BYTES as usize
        || page == 0
        || edits.is_empty()
        || edits.len() > 1024
    {
        return Err("invalid reference geometry".into());
    }
    let mut map = vec![None; base.len()];
    let mut data = Vec::new();
    let mut parts = vec![];
    let mut next = 0;
    for (id, e) in edits.iter().enumerate() {
        let left = e.at as usize;
        let right = left + e.remove as usize;
        if left < next
            || right > base.len()
            || id > 0 && e.at <= edits[id - 1].at
            || (left == right && e.insert.is_empty())
            || data.len() + left - next + e.insert.len() > super::cover::MAX_BYTES as usize
        {
            return Err("invalid reference edit".into());
        }
        for i in next..left {
            map[i] = Some(data.len());
            data.push(base[i]);
        }
        if !e.insert.is_empty() {
            parts.push((data.len(), measured(&e.insert, None)));
            data.extend_from_slice(&e.insert);
        }
        next = right;
    }
    for i in next..base.len() {
        map[i] = Some(data.len());
        data.push(base[i]);
    }
    if data.is_empty() || data.len() > super::cover::MAX_BYTES as usize {
        return Err("invalid reference output".into());
    }
    copy_tree(base, &map, page as usize, &mut parts);
    parts.sort_by_key(|p| p.0);
    let mut offset = 0;
    for (at, seal) in &parts {
        if *at != offset {
            return Err("gap in reference cover".into());
        }
        offset += seal.len as usize;
    }
    if offset != data.len() {
        return Err("short reference".into());
    }
    let seal = fold(&data, &parts);
    Ok((data, seal))
}
