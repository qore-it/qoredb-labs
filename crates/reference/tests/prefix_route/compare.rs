//! Balanced and skewed populations compared with fixed and directory controls.
use super::codec::{Capsule, Id, PERM_SLOTS, PermPage};
use super::map::Map;
use super::route::{RegionRoute, Target, encode_targets, region_of};
use serde_json::{Value, json};

fn targets(members: &[Vec<Id>]) -> Result<(Vec<Target>, usize), &'static str> {
    let mut out = Vec::new();
    let mut pilots = 0usize;
    let mut next_page = 0;
    let mut ordinal = 1u64;
    for chunk in members {
        let page_count = chunk.len().div_ceil(PERM_SLOTS);
        let mut items = Vec::new();
        for (local, part) in chunk.chunks(PERM_SLOTS).enumerate() {
            let entries = part.iter().copied().zip(ordinal..).collect();
            let page = PermPage::decode(&PermPage::new(entries)?.encode())?;
            for (i, name) in part.iter().enumerate() {
                assert_eq!(page.find(name), Some(ordinal + i as u64));
                items.push((name.to_vec(), local as u8));
            }
            ordinal += part.len() as u64;
        }
        let pilot = if page_count == 1 {
            Vec::new()
        } else {
            let map = Map::build(&items, page_count as u8).map_err(|_| "pilot build")?;
            if items.iter().any(|(k, l)| map.get(k) != *l) {
                return Err("pilot route");
            }
            map.encode()
        };
        pilots += pilot.len();
        let end = next_page + page_count as u32;
        out.push(Target::Perm {
            pages: (next_page..end).collect(),
            pilot,
        });
        next_page = end;
    }
    if out.len() != 4 {
        return Err("leaf count");
    }
    Ok((out, pilots))
}

fn split(names: &[Id], counts: [usize; 4]) -> Vec<Vec<Id>> {
    let mut at = 0usize;
    let mut out = Vec::new();
    for count in counts {
        out.push(names[at..at + count].to_vec());
        at += count;
    }
    out
}

fn measure(population: &str, names: &[Id], counts: [usize; 4]) -> Result<Value, &'static str> {
    if counts.contains(&0) || counts.iter().sum::<usize>() != names.len() {
        return Err("leaf counts");
    }
    let members = split(names, counts);
    let (targets, pilot_bytes) = targets(&members)?;
    let target_bytes = encode_targets(&targets)?.len();
    let pages = counts.iter().map(|n| n.div_ceil(PERM_SLOTS)).sum::<usize>();
    let seals_bytes = pages * 32;
    let (fixed, fixed_stats) = RegionRoute::compose(0, &targets, &members, false)?;
    let (variable, variable_stats) = RegionRoute::compose(0, &targets, &members, true)?;
    let label_items: Vec<(Vec<u8>, u8)> = members
        .iter()
        .enumerate()
        .flat_map(|(leaf, list)| list.iter().map(move |n| (n.to_vec(), leaf as u8)))
        .collect();
    let label_map = Map::build(&label_items, 4).map_err(|_| "label build")?;
    let mut directory = (names.len() as u16).to_le_bytes().to_vec();
    let mut flat_items = Vec::new();
    let mut page = 0_u8;
    for (leaf, group) in members.iter().enumerate() {
        for chunk in group.chunks(PERM_SLOTS) {
            for name in chunk {
                directory.extend_from_slice(name);
                directory.push(leaf as u8);
                flat_items.push((name.to_vec(), page));
            }
            page += 1;
        }
    }
    let flat = Map::build(&flat_items, page).map_err(|_| "page map build")?;
    let fixed_map = fixed.map()?;
    let variable_map = variable.map()?;
    for ((k, l), (name, p)) in label_items.iter().zip(&flat_items) {
        let key: &Id = k.as_slice().try_into().unwrap();
        let expected = &targets[usize::from(*l)];
        let direct = directory[2..]
            .as_chunks::<17>()
            .0
            .iter()
            .find(|r| r[..16] == k[..]);
        if direct.map(|r| r[16]) != Some(*l)
            || label_map.get(k) != *l
            || name != k
            || flat.get(k) != *p
            || &fixed.trail(&fixed_map, key)?.0 != expected
            || &variable.trail(&variable_map, key)?.0 != expected
        {
            return Err("label route");
        }
    }
    let label_bytes = label_map.encode().len();
    let directory_bytes = directory.len();
    let route_fixed = fixed.encode()?.len();
    let route_variable = variable.encode()?.len();
    let fixed_total = route_fixed + seals_bytes;
    let variable_total = route_variable + seals_bytes;
    let label_total = label_bytes + target_bytes + seals_bytes;
    let directory_total = directory_bytes + target_bytes + seals_bytes;
    Ok(json!({
        "population": population,
        "members": names.len(),
        "counts": counts,
        "pages": pages,
        "flat_page_label": {
            "map_bytes":flat.encode().len(), "page_ids_bytes":pages*4,
            "total_bytes":flat.encode().len()+pages*4+seals_bytes,
        },
        "fixed_prefix": {
            "equations": fixed_stats.equations, "max_depth": fixed_stats.max_depth,
            "map_bytes": fixed_stats.map_bytes, "tree_bytes": fixed_stats.tree_bytes,
            "pilot_bytes": fixed_stats.pilot_bytes, "route_bytes": route_fixed,
            "seals_bytes": seals_bytes, "total_bytes": fixed_total,
        },
        "variable_prefix": {
            "equations": variable_stats.equations, "max_depth": variable_stats.max_depth,
            "map_bytes": variable_stats.map_bytes, "tree_bytes": variable_stats.tree_bytes,
            "pilot_bytes": variable_stats.pilot_bytes, "route_bytes": route_variable,
            "seals_bytes": seals_bytes, "total_bytes": variable_total,
        },
        "fixed_label": {
            "labels": 4, "map_bytes": label_bytes, "target_bytes": target_bytes,
            "seals_bytes": seals_bytes, "total_bytes": label_total,
        },
        "directory": {
            "bytes": directory_bytes, "target_bytes": target_bytes,
            "seals_bytes": seals_bytes, "total_bytes": directory_total,
        },
        "pilot_bytes": pilot_bytes,
        "shorter_code_on_population": variable_stats.equations < fixed_stats.equations,
        "shorter_variable_route": route_variable < route_fixed,
        "variable_beats_fixed_label": variable_total < label_total,
        "variable_beats_directory": variable_total < directory_total,
    }))
}

pub fn report(rows: &[Capsule]) -> Result<Value, &'static str> {
    let names: Vec<Id> = rows
        .iter()
        .filter(|c| region_of(&c.name) == 0)
        .map(|c| c.name)
        .collect();
    if names.len() < 8 {
        return Err("region names");
    }
    let n = names.len();
    let q = n / 4;
    let balanced = measure("balanced", &names, [q, q, q, n - 3 * q])?;
    let skewed = measure("skewed", &names, [n - 3, 1, 1, 1])?;
    Ok(json!({
        "region": 0,
        "names": n,
        "balanced": balanced,
        "skewed": skewed,
    }))
}
