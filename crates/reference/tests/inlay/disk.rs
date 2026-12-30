//! Two-slot selector, immutable pages, and bounded recovery from a trusted pin.
use crate::model::{Manifest, Owner};
use crate::wire::{self, Answer, Handle, MAX_OWNER, MAX_SLICES, PAGE, Page, Result, SLOTS};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
const SLOT_MAGIC: &[u8; 8] = b"QINSLOT1";
macro_rules! meter {
    ($($field:ident),* $(,)?) => {
        #[derive(Default, Clone, Serialize)]
        pub struct Meter { $(pub $field: u64,)* }
        impl Meter {
            pub fn merge(&mut self, other: &Meter) {
                let peak=self.peak_pages.max(other.peak_pages);
                let bytes=self.max_slot_bytes.max(other.max_slot_bytes);
                $(self.$field += other.$field;)*
                self.peak_pages=peak;
                self.max_slot_bytes=bytes;
            }
        }
    };
}
meter!(
    page_reads,
    page_read_bytes,
    page_writes,
    page_write_bytes,
    page_seals,
    peak_pages,
    max_slot_bytes,
    pointer_bytes_read,
    rechecks,
    admitted,
    checked_outputs,
    tape_verification_bytes,
    owner_slots_read,
    selector_writes,
    selector_write_bytes,
    selector_readback_bytes,
    directory_writes,
    directory_write_bytes,
    metadata_write_bytes,
    alloc_writes,
    alloc_write_bytes,
    tape_reads,
    tape_read_bytes,
    tape_writes,
    tape_write_bytes,
    retired_pages,
    retired_bytes,
    abandoned_pages,
    abandoned_bytes,
    abandoned_tape_bytes,
    open_pages,
    open_slots,
    cleanup_pages,
    withheld_reads,
    owner_new,
    owner_one_kept,
    owner_second_rewritten,
    owner_repartitioned,
);
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Interrupt {
    None,
    BeforeSelector,
    AfterSelector,
}
pub fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}
pub fn page_path(dir: &Path, page: u64) -> PathBuf {
    dir.join("pages").join(format!("p{page:016x}.bin"))
}
pub fn tape_path(dir: &Path) -> PathBuf {
    dir.join("tape.bin")
}
pub fn slot_path(dir: &Path, idx: usize) -> PathBuf {
    dir.join(format!("slot{idx}"))
}
fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|d| d.sync_all())
        .map_err(|_| "sync dir")
}
fn write_rename(path: &Path, temp: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::create(temp).map_err(|_| "stage write")?;
    file.write_all(bytes).map_err(|_| "stage write")?;
    file.sync_all().map_err(|_| "stage sync")?;
    fs::rename(temp, path).map_err(|_| "stage rename")?;
    sync_dir(path.parent().unwrap())
}
pub fn slot_bytes(m: &Manifest) -> Vec<u8> {
    let payload = m.encode();
    let mut out = Vec::with_capacity(20 + payload.len() + 32);
    out.extend_from_slice(SLOT_MAGIC);
    out.extend_from_slice(&m.epoch.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    let digest = sha(&out);
    out.extend_from_slice(&digest);
    out
}
pub fn slot_decode(raw: &[u8]) -> Result<Manifest> {
    need!(raw.len() >= 52 && &raw[..8] == SLOT_MAGIC, "slot header");
    let epoch = u64::from_le_bytes(raw[8..16].try_into().unwrap());
    let len = u32::from_le_bytes(raw[16..20].try_into().unwrap()) as usize;
    need!(
        raw.len() == 52 + len && sha(&raw[..20 + len]) == raw[20 + len..],
        "slot digest"
    );
    let manifest = Manifest::decode(&raw[20..20 + len])?;
    need!(manifest.epoch == epoch, "slot epoch");
    Ok(manifest)
}
pub fn write_slot(dir: &Path, idx: usize, m: &Manifest, meter: &mut Meter) -> Result<()> {
    let bytes = slot_bytes(m);
    need!(slot_decode(&bytes)? == *m, "slot roundtrip");
    meter.max_slot_bytes = meter.max_slot_bytes.max(bytes.len() as u64);
    let path = slot_path(dir, idx);
    write_rename(&path, &dir.join(format!("slot{idx}.tmp")), &bytes)?;
    let read = fs::read(&path).map_err(|_| "slot readback")?;
    need!(read == bytes, "slot readback");
    meter.selector_writes += 1;
    meter.selector_write_bytes += bytes.len() as u64;
    meter.selector_readback_bytes += read.len() as u64;
    meter.directory_writes += 1;
    meter.directory_write_bytes += m.encode().len() as u64;
    meter.metadata_write_bytes += bytes.len() as u64;
    Ok(())
}
pub fn write_pointer(dir: &Path, manifest: &Manifest, meter: &mut Meter) -> Result<()> {
    let mut bytes = vec![(manifest.epoch & 1) as u8];
    bytes.extend_from_slice(&sha(&manifest.encode()));
    write_rename(&dir.join("current"), &dir.join("current.tmp"), &bytes)?;
    need!(
        fs::read(dir.join("current")).map_err(|_| "selector readback")? == bytes,
        "selector readback"
    );
    meter.selector_writes += 1;
    meter.selector_write_bytes += 33;
    meter.selector_readback_bytes += 33;
    meter.metadata_write_bytes += 33;
    Ok(())
}
pub fn selected(dir: &Path, digest: [u8; 32], epoch: u64, meter: &mut Meter) -> Result<usize> {
    let raw = fs::read(dir.join("current")).map_err(|_| "missing selector")?;
    meter.pointer_bytes_read += raw.len() as u64;
    need!(
        raw.len() == 33 && raw[0] == (epoch & 1) as u8 && raw[1..] == digest,
        "stale selector"
    );
    Ok(usize::from(raw[0]))
}
pub fn read_alloc(dir: &Path) -> Result<u64> {
    let raw: [u8; 8] = fs::read(dir.join("alloc"))
        .map_err(|_| "missing alloc")?
        .try_into()
        .map_err(|_| "alloc width")?;
    Ok(u64::from_le_bytes(raw))
}
pub fn reserve(dir: &Path, count: u64, meter: &mut Meter) -> Result<u64> {
    let old = read_alloc(dir)?;
    if count > 0 {
        let new = old.checked_add(count).ok_or("page alloc")?;
        write_rename(
            &dir.join("alloc"),
            &dir.join("alloc.tmp"),
            &new.to_le_bytes(),
        )?;
        meter.alloc_writes += 1;
        meter.alloc_write_bytes += 8;
        meter.metadata_write_bytes += 8;
    }
    Ok(old)
}
pub fn publish(
    dir: &Path,
    before: &Manifest,
    new: &Manifest,
    interrupt: Interrupt,
    meter: &mut Meter,
) -> Result<()> {
    need!(
        new.epoch == before.epoch.checked_add(1).ok_or("epoch")?
            && new.through >= before.through
            && new.coverage() >= before.coverage(),
        "wrong predecessor"
    );
    selected(dir, sha(&before.encode()), before.epoch, meter)?;
    meter.peak_pages = meter
        .peak_pages
        .max(live_pages(before).union(&live_pages(new)).count() as u64);
    write_slot(dir, (new.epoch as usize) & 1, new, meter)?;
    if interrupt == Interrupt::BeforeSelector {
        return Err("interrupted-before-selector");
    }
    write_pointer(dir, new, meter)?;
    meter.admitted += 1;
    if interrupt == Interrupt::AfterSelector {
        return Err("interrupted-after-selector");
    }
    Ok(())
}
pub fn live_pages(m: &Manifest) -> BTreeSet<u64> {
    m.owners
        .iter()
        .flat_map(|o| o.slices.iter().map(|s| s.page))
        .collect()
}
pub fn retire_pages(
    dir: &Path,
    before: &Manifest,
    after: &Manifest,
    meter: &mut Meter,
) -> Result<()> {
    for page in live_pages(before).difference(&live_pages(after)) {
        fs::remove_file(page_path(dir, *page)).map_err(|_| "retire page")?;
        meter.retired_pages += 1;
        meter.retired_bytes += PAGE as u64;
    }
    Ok(())
}
pub fn read_page(
    dir: &Path,
    manifest: &Manifest,
    page: u64,
    withheld: &BTreeSet<u64>,
    meter: &mut Meter,
) -> Result<Page> {
    if withheld.contains(&page) {
        meter.withheld_reads += 1;
        return Err("withheld");
    }
    let (used, digest) = manifest.page_info(page)?;
    let raw = fs::read(page_path(dir, page)).map_err(|_| "missing-page")?;
    meter.page_reads += 1;
    meter.page_read_bytes += raw.len() as u64;
    let raw: [u8; PAGE] = raw.try_into().map_err(|_| "page size")?;
    let decoded = Page::decode(&raw, page, used)?;
    need!(sha(&raw) == digest, "page digest");
    Ok(decoded)
}
pub type PageShape = BTreeMap<u64, ([bool; SLOTS], [u8; 32], u8)>;
pub fn shape(m: &Manifest) -> Result<PageShape> {
    need!(
        m.coverage() <= wire::LIMIT && m.owners.len() <= wire::MAX_ROUTES,
        "directory limit"
    );
    need!(
        m.front.len() <= wire::FRONT && m.split_at <= m.through,
        "front shape"
    );
    let mut pages: BTreeMap<u64, ([bool; SLOTS], [u8; 32], u8)> = BTreeMap::new();
    let mut legacy_total = 0u64;
    for owner in &m.owners {
        if m.split_at == 0 {
            need!(
                owner.width == 32 && owner.legacy.is_none() && !owner.slices.is_empty(),
                "owner phase"
            );
        } else {
            need!(
                match owner.width {
                    32 => owner.legacy.is_some() && owner.slices.is_empty(),
                    37 => owner.legacy.is_none() && !owner.slices.is_empty(),
                    _ => false,
                },
                "owner phase"
            );
        }
        need!(
            owner.total() <= MAX_OWNER && owner.slices.len() <= MAX_SLICES,
            "owner shape"
        );
        if let Some(legacy) = &owner.legacy {
            need!(
                owner.width == 32 && legacy.parent == owner.prefix as u32,
                "legacy parent"
            );
            let ids = legacy.ids()?;
            legacy_total += ids.len() as u64;
            need!(
                ids.iter()
                    .all(|&c| ((u64::from(legacy.parent) << 5) | u64::from(c)) < (1u64 << 37)),
                "legacy prefix"
            );
        }
        for s in &owner.slices {
            let end = usize::from(s.offset) + usize::from(s.len);
            need!(
                s.page > 0
                    && s.page < m.next_page
                    && (1..=SLOTS as u8).contains(&s.len)
                    && s.used > 0
                    && s.used <= SLOTS as u8
                    && end <= usize::from(s.used),
                "owner slice"
            );
            let entry = pages
                .entry(s.page)
                .or_insert(([false; SLOTS], s.digest, s.used));
            need!(entry.1 == s.digest && entry.2 == s.used, "page digest");
            for slot in &mut entry.0[usize::from(s.offset)..end] {
                need!(!*slot, "slot overlap");
                *slot = true;
            }
        }
    }
    need!(
        m.split_at == 0 || legacy_total == m.split_at,
        "legacy total"
    );
    Ok(pages)
}

// Deliberately exhaustive check for the one-time split and for the
// offline oracle. Not used by ordinary open, append or slice flush.
pub fn audit(dir: &Path, m: &Manifest, tape: &[u8], meter: &mut Meter) -> Result<()> {
    let pages = shape(m)?;
    let mut slots = BTreeMap::new();
    let mut seen_ords = BTreeSet::new();
    for (page, (_, digest, used)) in pages {
        let raw: [u8; PAGE] = fs::read(page_path(dir, page))
            .map_err(|_| "missing-page")?
            .try_into()
            .map_err(|_| "page size")?;
        let decoded = Page::decode(&raw, page, usize::from(used))?;
        need!(sha(&raw) == digest, "page digest");
        meter.open_pages += 1;
        meter.open_slots += u64::from(used);
        slots.insert(page, decoded.entries);
    }
    let mut ids = BTreeSet::new();
    for owner in m.owners.iter().filter(|o| !o.slices.is_empty()) {
        let mut last = 0u64;
        for s in &owner.slices {
            let entries = &slots[&s.page];
            let start = usize::from(s.offset);
            for entry in &entries[start..start + usize::from(s.len)] {
                need!(
                    entry.ordinal > last
                        && entry.ordinal <= m.through
                        && seen_ords.insert(entry.ordinal),
                    "ordinal coverage"
                );
                last = entry.ordinal;
                let y = wire::full(owner.prefix, owner.width, &entry.rem)?;
                need!(
                    wire::prefix(y, owner.width)? == owner.prefix && ids.insert(y),
                    "owner binding"
                );
            }
        }
    }
    need!(seen_ords.len() == m.through as usize, "ordinal coverage");
    let mut pos = m.through;
    for cap in &m.front {
        pos += 1;
        need!(
            cap.position == pos && ids.insert(u128::from_be_bytes(wire::permute(&cap.name))),
            "front binding"
        );
    }
    need!(tape.len() == m.through as usize * wire::ANSWER, "tape cut");
    need!(
        tape.chunks(PAGE).map(sha).eq(m.tape_seals.iter().copied()),
        "tape seal"
    );
    if m.split_at > 0 {
        need!(
            m.through >= m.split_at
                && sha(&tape[..m.split_at as usize * wire::ANSWER]) == m.old_tape,
            "old tape"
        );
    }
    let slot_entry = |owner: &Owner, rank: u32| -> Result<wire::Entry> {
        let (si, local) = owner.rank(rank)?;
        let s = &owner.slices[si];
        slots
            .get(&s.page)
            .and_then(|e| e.get(usize::from(s.offset) + local))
            .copied()
            .ok_or("page pointer")
    };
    for ordinal in 1..=m.through {
        let start = (ordinal as usize - 1) * wire::ANSWER;
        let raw: [u8; wire::ANSWER] = tape[start..start + wire::ANSWER].try_into().unwrap();
        let answer = Answer::decode(&raw)?;
        let wide = m.split_at > 0 && ordinal > m.split_at;
        let (prefix, width, rank) = match Handle::decode(&answer.handle, wide)? {
            Handle::New { prefix, rank } if wide => (prefix, 37, rank),
            Handle::Old { prefix, rank } if !wide && m.split_at > 0 => {
                let owner = m
                    .owners
                    .iter()
                    .find(|o| o.width == 32 && o.prefix == u64::from(prefix) && o.legacy.is_some())
                    .ok_or("missing owner")?;
                let (q, nr) = owner.legacy.as_ref().unwrap().old_to_new(rank)?;
                (q, 37, nr)
            }
            Handle::Old { prefix, rank } if !wide => (u64::from(prefix), 32, rank),
            _ => return Err("handle phase"),
        };
        let owner = m
            .owners
            .iter()
            .find(|o| o.width == width && o.prefix == prefix && !o.slices.is_empty())
            .ok_or("missing owner")?;
        let entry = slot_entry(owner, rank)?;
        need!(entry.ordinal == ordinal, "ordinal binding");
        let y = wire::full(prefix, width, &entry.rem)?;
        answer.capsule(wire::unpermute(&y.to_be_bytes()), ordinal)?;
    }
    Ok(())
}
pub fn load(dir: &Path, gate: &crate::store::Gate) -> Result<(Manifest, Meter)> {
    need!(gate.allowed(), "denied");
    let mut meter = Meter::default();
    let idx = selected(dir, gate.selected, gate.epoch, &mut meter)?;
    let raw = fs::read(slot_path(dir, idx)).map_err(|_| "missing-slot")?;
    let manifest = slot_decode(&raw)?;
    need!(
        manifest.epoch == gate.epoch && sha(&manifest.encode()) == gate.selected,
        "stale slot"
    );
    shape(&manifest)?;
    meter.selector_readback_bytes += raw.len() as u64;
    let limit = read_alloc(dir)?;
    let unselected = limit
        .checked_sub(manifest.next_page)
        .ok_or("alloc behind selector")?;
    need!(unselected <= wire::MAX_ROUTES as u64 * 2, "cleanup budget");
    let tape_len = fs::metadata(tape_path(dir))
        .map_err(|_| "missing-tape")?
        .len();
    let expected = manifest.through * wire::ANSWER as u64;
    let extra = tape_len.checked_sub(expected).ok_or("tape cut")?;
    need!(
        extra <= (wire::FRONT * wire::ANSWER) as u64,
        "tape cleanup budget"
    );
    let live = live_pages(&manifest);
    let cleanup = manifest
        .retired
        .iter()
        .copied()
        .chain(manifest.next_page..limit);
    for page in cleanup {
        need!(
            !live.contains(&page) && page > 0 && page < limit,
            "unsafe retirement"
        );
        let path = page_path(dir, page);
        if !path.try_exists().map_err(|_| "page metadata")? {
            continue;
        }
        let bytes = fs::metadata(&path).map_err(|_| "page metadata")?.len();
        fs::remove_file(path).map_err(|_| "page cleanup")?;
        meter.cleanup_pages += 1;
        if page < manifest.next_page {
            meter.retired_pages += 1;
            meter.retired_bytes += bytes;
        } else {
            meter.abandoned_pages += 1;
            meter.abandoned_bytes += bytes;
        }
    }
    sync_dir(&dir.join("pages"))?;
    if extra > 0 {
        OpenOptions::new()
            .write(true)
            .open(tape_path(dir))
            .and_then(|f| {
                f.set_len(expected)?;
                f.sync_all()
            })
            .map_err(|_| "tape cleanup")?;
        meter.abandoned_tape_bytes += extra;
    }
    Ok((manifest, meter))
}
