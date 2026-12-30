//! Full independent file coverage and oracle validation.
use super::codec::Capsule;
use super::format::{
    self, Correction, Endpoint, Entry, Result, Root, Tape, halves, need, opposite_half,
};
use super::store::{self, Kind, Meter};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Summary {
    pub root_bytes: u64,
    pub pages: u64,
    pub tape_sectors: u64,
    pub corrections: u64,
    pub correction_entries: u64,
    pub entries: u64,
    pub front: u64,
}

pub fn validate(cold: &Path, root: &Root, ordered: &[Capsule], m: &mut Meter) -> Result<Summary> {
    root.check()?;
    let encoded = root.encode()?;
    need(Root::decode(&encoded)? == *root, "root roundtrip")?;
    let coverage = root.coverage();
    need(ordered.len() as u64 == coverage, "oracle length")?;

    let mut placements: BTreeMap<u64, (Endpoint, Entry)> = BTreeMap::new();
    let mut entries = 0u64;
    for desc in &root.pages {
        let raw = store::read_blob_at(cold, desc.link, Kind::Page, m, None)?;
        let bytes: &[u8; format::PAGE] = raw.as_slice().try_into().map_err(|_| "page width")?;
        let page = format::decode_page(bytes, desc.token, desc.count)?;
        need(
            format::page_token(desc.owner, &page)? == desc.token,
            "page owner",
        )?;
        need(page.len() == usize::from(desc.count), "page count")?;
        need(page.len() <= usize::from(root.page_cap), "page cap audit")?;
        need(
            matches!(desc.owner.scope, 1 | 2) && desc.owner.side <= 1,
            "owner",
        )?;
        for entry in page {
            need(entry.ordinal <= coverage, "page ordinal")?;
            let previous = placements.insert(entry.ordinal, (desc.owner, entry));
            need(previous.is_none(), "duplicate placement")?;
            entries += 1;
        }
    }
    need(entries == coverage, "entry coverage")?;
    for ordinal in 1..=coverage {
        need(placements.contains_key(&ordinal), "missing ordinal")?;
    }

    let mut tape_bytes = vec![0u8; root.tape.len() * format::TAPE_SECTOR];
    for (sector, link) in root.tape.iter().enumerate() {
        let raw = store::read_blob_at(cold, *link, Kind::Tape, m, None)?;
        need(raw.len() == format::TAPE_SECTOR, "tape width")?;
        let base = sector * format::TAPE_SECTOR;
        tape_bytes[base..base + format::TAPE_SECTOR].copy_from_slice(&raw);
    }
    let used = usize::try_from(coverage).map_err(|_| "coverage")? * format::TAPE_BYTES;
    need(
        tape_bytes[used..].iter().all(|&byte| byte == 0),
        "tape tail",
    )?;

    let mut corrections: BTreeMap<u64, Correction> = BTreeMap::new();
    let mut correction_entries = 0u64;
    for desc in &root.corrections {
        let raw = store::read_blob_at(cold, desc.link, Kind::Correction, m, None)?;
        let bytes: &[u8; format::CORRECTION_BYTES] =
            raw.as_slice().try_into().map_err(|_| "correction width")?;
        let corr = Correction::decode(bytes)?;
        need(corr.mask != 0, "empty correction file")?;
        for slot in 0..format::CORRECTION_SLOTS {
            if corr.present(slot) {
                let ordinal = desc.sector * format::CORRECTION_SLOTS as u64 + slot as u64 + 1;
                need(ordinal <= coverage, "correction ordinal")?;
                correction_entries += 1;
            }
        }
        corrections.insert(desc.sector, corr);
    }

    for ordinal in 1..=coverage {
        let index = usize::try_from(ordinal - 1).map_err(|_| "ordinal")?;
        let expected = &ordered[index];
        need(expected.position == ordinal, "oracle position")?;
        need(matches!(expected.scope, 1 | 2), "oracle scope")?;
        let raw: &[u8; format::TAPE_BYTES] = tape_bytes
            [index * format::TAPE_BYTES..(index + 1) * format::TAPE_BYTES]
            .try_into()
            .unwrap();
        let tape = Tape::decode(raw)?;
        need(tape.scope == expected.scope, "tape scope oracle")?;
        need(tape.intent == expected.intent, "tape intent oracle")?;
        need(tape.origin == expected.origin, "tape origin oracle")?;
        need(tape.events == expected.events, "tape events oracle")?;
        need(
            tape.base_conflict() == expected.conflict,
            "tape conflict oracle",
        )?;
        need(
            tape.chosen == format::half(&expected.name, tape.side())?,
            "tape chosen oracle",
        )?;
        let (placed, entry) = placements.get(&ordinal).ok_or("placement missing")?;
        need(placed.scope == expected.scope, "placement scope")?;
        let (left, right) = halves(&expected.name);
        need(
            placed.value == if placed.side == 0 { left } else { right },
            "placement value",
        )?;
        need(
            entry.opposite == if placed.side == 0 { right } else { left },
            "placement opposite",
        )?;
        let (sector, slot) = format::correction_address(ordinal)?;
        if let Some(corr) = corrections.get(&sector)
            && corr.present(slot)
        {
            let expected_missing = opposite_half(&expected.name, tape.side())?;
            need(corr.halves[slot] == expected_missing, "correction oracle")?;
        } else {
            let chosen = Endpoint::new(expected.scope, tape.side(), tape.chosen)?;
            need(*placed == chosen, "missing correction")?;
        }
    }

    Ok(Summary {
        root_bytes: encoded.len() as u64,
        pages: root.pages.len() as u64,
        tape_sectors: root.tape.len() as u64,
        corrections: root.corrections.len() as u64,
        correction_entries,
        entries,
        front: root.front.len() as u64,
    })
}
