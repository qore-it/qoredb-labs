//! Independently build D054 directory and prefix-leaf bytes from D053 scalar history.
use super::super::super::encoding::Expected;
use super::*;
use std::collections::BTreeMap;

const SLOTS: usize = 1536;
const GROUP: usize = 8;
const PER_VOLUME: usize = GROUP / 2;
const COHORT: usize = 24;
const COHORTS: usize = 64;
const COMMITS: usize = 72;
const BASE: usize = 129;
const SPARSE_CAP: usize = 340;
const MODE2_CAP: usize = 1024;

struct Segment {
    pattern: [u8; COHORT],
    entries: Vec<(u8, i64)>,
}

fn parse_segment(
    rows: &[(Value, Value)],
    docs: &mut std::slice::Iter<'_, Value>,
) -> Result<Segment> {
    let mut widths = Vec::with_capacity(SLOTS);
    let mut entries = Vec::with_capacity(COHORTS * COMMITS);
    for (input, decision) in rows {
        let writes = input
            .get("writes")
            .and_then(Value::as_array)
            .ok_or_else(|| bad("directory writes"))?;
        require(writes.len() <= 4, "directory width overflow")?;
        let verdict = decision
            .get("verdict")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("directory verdict"))?;
        let committed = verdict == "Committed";
        widths.push(writes.len() as u8 + if committed { 8 } else { 0 });
        if committed {
            for _ in writes {
                let doc = docs
                    .next()
                    .ok_or_else(|| bad("missing directory document"))?;
                let key = number(doc, "key")?;
                require(key <= u8::MAX as u64, "directory key out of range")?;
                let time = doc
                    .get("time")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| bad("directory time"))?;
                entries.push((key as u8, time));
            }
        }
    }
    require(widths.len() == SLOTS, "directory segment rows")?;
    require(
        entries.len() == COHORTS * COMMITS,
        "directory segment commits",
    )?;
    let pattern: [u8; COHORT] = widths[..COHORT]
        .try_into()
        .map_err(|_| bad("directory width pattern"))?;
    require(
        widths.as_chunks::<COHORT>().0.iter().all(|w| w == &pattern),
        "directory width pattern",
    )?;
    let commits: usize = pattern
        .iter()
        .map(|&w| usize::from(if w & 8 != 0 { w & 7 } else { 0 }))
        .sum();
    require(commits == COMMITS, "directory commit pattern")?;
    Ok(Segment { pattern, entries })
}

fn sparse(entries: &[(u8, i64)]) -> Option<Vec<u8>> {
    if entries.len() != COHORTS * COMMITS {
        return None;
    }
    let mut ordered = Vec::with_capacity(entries.len());
    for &(key, time) in entries {
        ordered.push((key, u8::try_from(time).ok()?));
    }
    let mut extra = Vec::with_capacity(COMMITS + COHORTS);
    extra.extend(ordered[..COMMITS].iter().map(|p| p.0));
    extra.extend(ordered.iter().step_by(COMMITS).map(|p| p.1));
    for (i, &(key, time)) in ordered.iter().enumerate() {
        let base_key = ordered[i % COMMITS].0;
        let base_time = ordered[i / COMMITS * COMMITS].1;
        if key != base_key || time != base_time {
            let ordinal = u16::try_from(i).ok()?;
            extra.extend(ordinal.to_le_bytes());
            extra.extend([key, time]);
        }
    }
    Some(extra)
}

fn mode2(entries: &[(u8, i64)]) -> Result<Option<Vec<u8>>> {
    if entries.len() != COHORTS * COMMITS {
        return Ok(None);
    }
    let (mut min, mut max) = (i64::MAX, i64::MIN);
    for &(_, time) in entries {
        min = min.min(time);
        max = max.max(time);
    }
    let Some(span_i) = max.checked_sub(min).and_then(|delta| delta.checked_add(1)) else {
        return Ok(None);
    };
    if !(1..=32).contains(&span_i) || i32::try_from(min).is_err() || i32::try_from(max).is_err() {
        return Ok(None);
    }
    let min_i32 = min as i32;
    let span = span_i as u8;
    let mut small = [0u8; COMMITS];
    let mut large = [0u8; COMMITS];
    let mut firsts = [0u8; COMMITS];
    let mut key_index = [0u8; COMMITS];
    let mut time_index = [0u8; COMMITS];
    let mut key_masks: Vec<u64> = Vec::new();
    let mut time_patterns: Vec<[u8; COHORTS]> = Vec::new();
    for j in 0..COMMITS {
        let mut keys = [0u8; 3];
        let mut distinct = 0usize;
        for c in 0..COHORTS {
            let key = entries[c * COMMITS + j].0;
            if !keys[..distinct].contains(&key) {
                if distinct == 2 {
                    return Ok(None);
                }
                keys[distinct] = key;
                distinct += 1;
            }
        }
        let smaller = keys[..distinct].iter().copied().min().unwrap_or(0);
        let larger = keys[..distinct].iter().copied().max().unwrap_or(0);
        small[j] = smaller;
        large[j] = larger;
        let mut mask = 0u64;
        for c in 0..COHORTS {
            if entries[c * COMMITS + j].0 != smaller {
                mask |= 1u64 << c;
            }
        }
        let ki = match key_masks.iter().position(|&m| m == mask) {
            Some(i) => i,
            None => {
                key_masks.push(mask);
                key_masks.len() - 1
            }
        };
        key_index[j] = u8::try_from(ki).map_err(|_| bad("directory key mask count"))?;
        let first_time = entries[j].1;
        firsts[j] = u8::try_from(first_time - min).map_err(|_| bad("directory first time"))?;
        let mut pattern = [0u8; COHORTS];
        for c in 0..COHORTS {
            let time = entries[c * COMMITS + j].1;
            pattern[c] = (time - first_time).rem_euclid(i64::from(span)) as u8;
        }
        let ti = match time_patterns.iter().position(|p| *p == pattern) {
            Some(i) => i,
            None => {
                time_patterns.push(pattern);
                time_patterns.len() - 1
            }
        };
        time_index[j] = u8::try_from(ti).map_err(|_| bad("directory time pattern count"))?;
    }
    let key_count = u8::try_from(key_masks.len()).map_err(|_| bad("directory key mask count"))?;
    let time_count =
        u8::try_from(time_patterns.len()).map_err(|_| bad("directory time pattern count"))?;
    let mut suffix =
        Vec::with_capacity(7 + COMMITS * 5 + key_masks.len() * 8 + time_patterns.len() * COHORTS);
    suffix.extend(min_i32.to_le_bytes());
    suffix.push(span);
    suffix.push(key_count);
    suffix.push(time_count);
    for j in 0..COMMITS {
        suffix.extend([small[j], large[j], key_index[j], firsts[j], time_index[j]]);
    }
    for mask in key_masks {
        suffix.extend(mask.to_le_bytes());
    }
    for pattern in time_patterns {
        suffix.extend(pattern);
    }
    Ok(Some(suffix))
}

fn rotate(entries: &[(u8, i64)]) -> Vec<(u8, i64)> {
    entries
        .iter()
        .enumerate()
        .map(|(i, &(key, _))| {
            let at = (i + i % COMMITS * COMMITS) % entries.len();
            (key, entries[at].1)
        })
        .collect()
}

fn charge(entries: &[(u8, i64)]) -> Result<Value> {
    let exceptions = sparse(entries).map(|extra| BASE + extra.len());
    let columns = mode2(entries)?;
    let size = columns.as_ref().map(|v| BASE + v.len());
    let chosen = if exceptions.is_some_and(|n| n <= SPARSE_CAP) {
        "sparse"
    } else if size.is_some_and(|n| n <= MODE2_CAP) {
        "columns"
    } else {
        "paid"
    };
    Ok(json!({"exception_bytes":exceptions,"column_bytes":size,
        "key_masks":columns.as_ref().map(|v|v[5]),"time_patterns":columns.as_ref().map(|v|v[6]),
        "selected":chosen}))
}

pub(super) fn transfer(s: &Series) -> Result<Vec<Value>> {
    let mut docs = s.documents.iter();
    let mut cases = vec![];
    for rows in s.rows.as_chunks::<SLOTS>().0 {
        let seg = parse_segment(rows, &mut docs)?;
        let shifted = rotate(&seg.entries);
        for col in 0..COMMITS {
            let counts = |v: &[(u8, i64)]| {
                let mut t = v[col..]
                    .iter()
                    .step_by(COMMITS)
                    .map(|entry| entry.1)
                    .collect::<Vec<_>>();
                t.sort_unstable();
                t
            };
            require(
                counts(&seg.entries) == counts(&shifted),
                "changed time frequencies",
            )?;
        }
        cases.push(json!({"original":charge(&seg.entries)?,"rotated":charge(&shifted)?}));
    }
    require(
        cases.len() == GROUP && docs.next().is_none(),
        "incomplete rotation control",
    )?;
    Ok(cases)
}

pub(super) struct Maps {
    pub directories: Vec<Vec<u8>>,
    pub leaves: Vec<Vec<u8>>,
    pub resident: Vec<bool>,
    pub minimum: i32,
}

pub(super) fn build(parts: &[Expected], s: &Series, adaptive: bool) -> Result<Maps> {
    require(parts.len() == GROUP, "directory parts count")?;
    require(
        s.rows.len() == GROUP * SLOTS && s.documents.len() == GROUP * COHORTS * COMMITS,
        "directory scalar size",
    )?;
    let mut docs = s.documents.iter();
    let mut segments = Vec::with_capacity(GROUP);
    let (mut global_min, mut global_max) = (i64::MAX, i64::MIN);
    for index in 0..GROUP {
        let start = index * SLOTS;
        let segment = parse_segment(&s.rows[start..start + SLOTS], &mut docs)?;
        for &(_, time) in &segment.entries {
            global_min = global_min.min(time);
            global_max = global_max.max(time);
        }
        segments.push(segment);
    }
    require(docs.next().is_none(), "directory extra documents")?;
    let span = global_max
        .checked_sub(global_min)
        .and_then(|delta| delta.checked_add(1))
        .ok_or_else(|| bad("directory history time span"))?;
    require((1..=32).contains(&span), "directory history time span")?;
    let mut directories = Vec::with_capacity(2);
    let mut leaves = Vec::with_capacity(2);
    let mut resident = Vec::with_capacity(GROUP);
    for volume in 0..2 {
        let mut directory = Vec::new();
        let mut pack = 0u32;
        let mut routes = 0u32;
        for local in 0..PER_VOLUME {
            let index = volume * PER_VOLUME + local;
            let part = &parts[index];
            require(
                part.root.len() >= 105 && !part.packs.is_empty(),
                "directory part size",
            )?;
            let segment = &segments[index];
            let mut block = Vec::with_capacity(BASE);
            block.extend([0u8; 2]);
            block.extend(pack.to_le_bytes());
            block.extend(routes.to_le_bytes());
            block.extend([1, 0]);
            block.extend(&part.root[..105]);
            for pair in segment.pattern.as_chunks::<2>().0 {
                block.push(pair[0] + 16 * pair[1]);
            }
            require(block.len() == BASE, "directory base length")?;
            if adaptive {
                if let Some(extra) = sparse(&segment.entries)
                    && block.len() + extra.len() <= SPARSE_CAP
                {
                    block[11] = 1;
                    block.extend(extra);
                } else if let Some(suffix) = mode2(&segment.entries)?
                    && block.len() + suffix.len() <= MODE2_CAP
                {
                    block[11] = 2;
                    block.extend(suffix);
                }
            }
            resident.push(block[11] != 0);
            let len = u16::try_from(block.len()).map_err(|_| bad("directory entry length"))?;
            block[..2].copy_from_slice(&len.to_le_bytes());
            directory.extend(block);
            let pack_len =
                u32::try_from(part.packs[0].len()).map_err(|_| bad("directory pack offset"))?;
            let route_len =
                u32::try_from(part.routes.len()).map_err(|_| bad("directory route offset"))?;
            pack = pack
                .checked_add(pack_len)
                .ok_or_else(|| bad("directory pack offset"))?;
            routes = routes
                .checked_add(route_len)
                .ok_or_else(|| bad("directory route offset"))?;
        }
        directories.push(directory);

        let mut bitmap = [0u8; 32];
        let mut masks = BTreeMap::<u8, u32>::new();
        for segment in &segments[volume * PER_VOLUME..volume * PER_VOLUME + PER_VOLUME] {
            for &(key, time) in &segment.entries {
                bitmap[(key / 8) as usize] |= 1u8 << (key % 8);
                *masks.entry(key).or_default() |= 1u32 << (time - global_min);
            }
        }
        let mut leaf = bitmap.to_vec();
        for mask in masks.values() {
            leaf.extend(mask.to_le_bytes());
        }
        leaves.push(leaf);
    }
    Ok(Maps {
        directories,
        leaves,
        resident,
        minimum: i32::try_from(global_min).map_err(|_| bad("directory time base"))?,
    })
}

#[cfg(test)]
mod tests;
