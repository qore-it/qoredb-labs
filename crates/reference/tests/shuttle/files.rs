//! Metered cell files, bounded selector/journal files and restart recovery.
use super::format::{
    ANSWER, Desc, LEAF_HEADER, LEAF_NAMES, LEAF_NSEALS, LEAF_ORDS, LEAF_OSEALS, LEAF_SIZE,
    LeafData, Name, Result, Selector, Slot, name_seal, need, ord_seal, sha256, tape_seal,
};
use super::gate::Gate;
use super::journal::Journal;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

macro_rules! meter_fields {
    ($($f:ident),* $(,)?) => {
        #[derive(Clone, Debug, Default, Serialize)]
        pub struct Meter { $(pub $f: u64,)* }
        impl Meter {
            pub fn merge(&mut self, other: &Meter) { $(self.$f += other.$f;)* }
            pub fn diff(&self, before: &Meter) -> Meter {
                Meter { $($f: self.$f - before.$f,)* }
            }
        }
    };
}

meter_fields!(
    data_reads,
    data_read_bytes,
    data_writes,
    data_write_bytes,
    data_readback_bytes,
    proof_reads,
    proof_read_bytes,
    proof_writes,
    proof_write_bytes,
    proof_readback_bytes,
    header_read_bytes,
    tape_reads,
    tape_read_bytes,
    tape_writes,
    tape_write_bytes,
    tape_readback_bytes,
    directory_reads,
    directory_read_bytes,
    directory_writes,
    directory_write_bytes,
    directory_readback_bytes,
    retired_directory_bytes,
    new_leaf_writes,
    new_leaf_write_bytes,
    new_leaf_readback_bytes,
    journal_write_bytes,
    journal_readback_bytes,
    journal_read_bytes,
    plan_read_bytes,
    validation_read_bytes,
    validation_leaf_reads,
    validation_tape_reads,
    validation_cell_reads,
    recovery_write_bytes,
    recovery_readback_bytes,
    recovery_read_bytes,
    recovery_rollbacks,
    recovery_validations,
    tape_truncated_bytes,
    abandoned_files,
    abandoned_bytes,
    retired_files,
    retired_bytes,
    carry_right,
    carry_left,
    new_siblings,
    pass_incoming,
    changed_cells
);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Recovery {
    Clean,
    RolledBack,
    ValidatedAfter,
}

pub fn leaf_path(dir: &Path, id: u32) -> PathBuf {
    dir.join("leaves").join(format!("l{id:08}.bin"))
}
pub fn selector_path(dir: &Path) -> PathBuf {
    dir.join("selector.bin")
}
pub fn selector_tmp_path(dir: &Path) -> PathBuf {
    dir.join("selector.tmp")
}
pub fn journal_path(dir: &Path) -> PathBuf {
    dir.join("journal.bin")
}
pub fn journal_tmp_path(dir: &Path) -> PathBuf {
    dir.join("journal.tmp")
}
pub fn tape_path(dir: &Path) -> PathBuf {
    dir.join("tape.bin")
}
pub fn tape_seal_path(dir: &Path) -> PathBuf {
    dir.join("tape.seal")
}

pub(super) fn sync_dir(path: &Path) -> Result<()> {
    File::open(path)
        .and_then(|d| d.sync_all())
        .map_err(|_| "dir sync")
}

pub fn read_at(path: &Path, offset: u64, buf: &mut [u8]) -> Result<()> {
    let file = File::open(path).map_err(|_| "miss-file")?;
    file.read_exact_at(buf, offset).map_err(|_| "short-read")
}

pub fn write_at_sync(path: &Path, offset: u64, buf: &[u8]) -> Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .open(path)
        .map_err(|_| "miss-file")?;
    file.write_all_at(buf, offset).map_err(|_| "short-write")?;
    file.sync_all().map_err(|_| "cell sync")
}

struct SelectorFile {
    selector: Selector,
    digest: [u8; 32],
}

fn encode_selector_file(sel: &Selector) -> Result<([u8; 32], Vec<u8>)> {
    let payload = sel.encode()?;
    let digest = sha256(&payload);
    let mut raw = payload;
    raw.extend_from_slice(&digest);
    need(
        raw.len() <= super::format::MAX_SELECTOR + 32,
        "selector file cap",
    )?;
    Ok((digest, raw))
}

fn read_selector_file(dir: &Path, m: &mut Meter) -> Result<SelectorFile> {
    let raw = fs::read(selector_path(dir)).map_err(|_| "miss-selector")?;
    m.directory_reads += 1;
    m.directory_read_bytes += raw.len() as u64;
    need(raw.len() > 32, "selector short")?;
    let split = raw.len() - 32;
    let digest: [u8; 32] = raw[split..].try_into().unwrap();
    need(sha256(&raw[..split]) == digest, "selector digest")?;
    let selector = Selector::decode(&raw[..split])?;
    Ok(SelectorFile { selector, digest })
}

pub fn selector_get(dir: &Path, m: &mut Meter) -> Result<(Selector, [u8; 32])> {
    let file = read_selector_file(dir, m)?;
    Ok((file.selector, file.digest))
}

pub fn stage_selector(dir: &Path, sel: &Selector, m: &mut Meter) -> Result<[u8; 32]> {
    let (digest, raw) = encode_selector_file(sel)?;
    let tmp = selector_tmp_path(dir);
    let _ = fs::remove_file(&tmp);
    let mut f = File::create(&tmp).map_err(|_| "selector temp")?;
    f.write_all(&raw).map_err(|_| "selector write")?;
    f.sync_all().map_err(|_| "selector sync")?;
    let read = fs::read(&tmp).map_err(|_| "selector readback")?;
    need(read == raw, "selector readback")?;
    m.directory_writes += 1;
    m.directory_write_bytes += raw.len() as u64;
    m.directory_readback_bytes += read.len() as u64;
    Ok(digest)
}

pub fn install_selector(dir: &Path, m: &mut Meter) -> Result<()> {
    let old_len = fs::metadata(selector_path(dir)).map_or(0, |x| x.len());
    fs::rename(selector_tmp_path(dir), selector_path(dir)).map_err(|_| "selector install")?;
    sync_dir(dir)?;
    m.retired_directory_bytes += old_len;
    Ok(())
}

pub fn write_selector_atomic(dir: &Path, sel: &Selector, m: &mut Meter) -> Result<[u8; 32]> {
    let digest = stage_selector(dir, sel, m)?;
    install_selector(dir, m)?;
    Ok(digest)
}

pub fn read_cell_value(path: &Path, offset: u64, len: usize) -> Result<Vec<u8>> {
    let mut out = vec![0u8; len];
    read_at(path, offset, &mut out)?;
    Ok(out)
}

pub fn decode_leaf(raw: &[u8], desc: &Desc) -> Result<LeafData> {
    need(raw.len() == LEAF_SIZE, "leaf width")?;
    need(&raw[..8] == super::format::LEAF_MAGIC, "leaf magic")?;
    let scope = raw[8];
    let id = u32::from_le_bytes(raw[9..13].try_into().unwrap());
    need(raw[13..LEAF_HEADER].iter().all(|&b| b == 0), "leaf header")?;
    need(scope == desc.scope && id == desc.id, "leaf identity")?;
    let mut slots = [None; super::format::B];
    for (i, slot) in slots.iter_mut().enumerate() {
        let no = LEAF_NAMES + i * 16;
        let name: Name = raw[no..no + 16].try_into().unwrap();
        let ns = LEAF_NSEALS + i * 32;
        let nseal: [u8; 32] = raw[ns..ns + 32].try_into().unwrap();
        let oo = LEAF_ORDS + i * 8;
        let ordinal = u64::from_le_bytes(raw[oo..oo + 8].try_into().unwrap());
        let os = LEAF_OSEALS + i * 32;
        let oseal: [u8; 32] = raw[os..os + 32].try_into().unwrap();
        if i >= usize::from(desc.count) {
            need(
                name == [0; 16] && nseal == [0; 32] && ordinal == 0 && oseal == [0; 32],
                "empty cell",
            )?;
        } else {
            need(ordinal != 0, "zero ordinal")?;
            need(name_seal(scope, id, i as u8, &name) == nseal, "name seal")?;
            need(
                ord_seal(scope, id, i as u8, &name, ordinal) == oseal,
                "ord seal",
            )?;
            *slot = Some(Slot { name, ordinal });
        }
    }
    let data = LeafData { id, scope, slots };
    need(data.desc()? == *desc, "leaf descriptor")?;
    Ok(data)
}

pub fn load_leaf(dir: &Path, desc: &Desc, m: &mut Meter) -> Result<LeafData> {
    let raw = fs::read(leaf_path(dir, desc.id)).map_err(|_| "miss-leaf")?;
    need(raw.len() == LEAF_SIZE, "leaf width")?;
    m.data_reads += 1;
    m.data_read_bytes += (super::format::B * (16 + 8)) as u64;
    m.proof_reads += 1;
    m.proof_read_bytes += (super::format::B * 32 * 2) as u64;
    m.header_read_bytes += LEAF_HEADER as u64;
    decode_leaf(&raw, desc)
}

pub fn read_leaf_header(dir: &Path, desc: &Desc, m: &mut Meter) -> Result<()> {
    let mut h = [0u8; LEAF_HEADER];
    read_at(&leaf_path(dir, desc.id), 0, &mut h)?;
    m.header_read_bytes += LEAF_HEADER as u64;
    need(&h[..8] == super::format::LEAF_MAGIC, "leaf magic")?;
    need(
        h[8] == desc.scope
            && u32::from_le_bytes(h[9..13].try_into().unwrap()) == desc.id
            && h[13..].iter().all(|&b| b == 0),
        "leaf header",
    )
}

pub fn read_name_lane(
    dir: &Path,
    desc: &Desc,
    m: &mut Meter,
) -> Result<[Option<Name>; super::format::B]> {
    read_leaf_header(dir, desc, m)?;
    let path = leaf_path(dir, desc.id);
    let mut names_raw = [0u8; super::format::B * 16];
    let mut seals_raw = [0u8; super::format::B * 32];
    read_at(&path, LEAF_NAMES as u64, &mut names_raw)?;
    read_at(&path, LEAF_NSEALS as u64, &mut seals_raw)?;
    m.data_reads += 1;
    m.data_read_bytes += names_raw.len() as u64;
    m.proof_reads += 1;
    m.proof_read_bytes += seals_raw.len() as u64;
    let mut out = [None; super::format::B];
    let mut h = sha2::Sha256::new();
    use sha2::Digest;
    h.update(b"shuttle-names");
    h.update(desc.id.to_le_bytes());
    h.update([desc.scope]);
    for i in 0..super::format::B {
        let name: Name = names_raw[i * 16..(i + 1) * 16].try_into().unwrap();
        let seal: [u8; 32] = seals_raw[i * 32..(i + 1) * 32].try_into().unwrap();
        h.update(name);
        h.update(seal);
        if i >= usize::from(desc.count) {
            need(name == [0; 16] && seal == [0; 32], "empty name seal")?;
        } else {
            need(
                name_seal(desc.scope, desc.id, i as u8, &name) == seal,
                "name seal",
            )?;
            out[i] = Some(name);
        }
    }
    let digest: [u8; 32] = h.finalize().into();
    need(digest == desc.names, "name lane digest")?;
    need(out.iter().flatten().next().is_some(), "empty selected leaf")?;
    let mut list: Vec<Name> = out.iter().flatten().copied().collect();
    list.sort_unstable();
    need(list.windows(2).all(|w| w[0] < w[1]), "duplicate names")?;
    need(list.first().copied() == Some(desc.cut), "cut mismatch")?;
    Ok(out)
}

pub fn read_ord_lane(
    dir: &Path,
    desc: &Desc,
    names: &[Option<Name>; super::format::B],
    m: &mut Meter,
) -> Result<[Option<u64>; super::format::B]> {
    let path = leaf_path(dir, desc.id);
    let mut ords_raw = [0u8; super::format::B * 8];
    let mut seals_raw = [0u8; super::format::B * 32];
    read_at(&path, LEAF_ORDS as u64, &mut ords_raw)?;
    read_at(&path, LEAF_OSEALS as u64, &mut seals_raw)?;
    m.data_reads += 1;
    m.data_read_bytes += ords_raw.len() as u64;
    m.proof_reads += 1;
    m.proof_read_bytes += seals_raw.len() as u64;
    let mut out = [None; super::format::B];
    let mut h = sha2::Sha256::new();
    use sha2::Digest;
    h.update(b"shuttle-ords");
    h.update(desc.id.to_le_bytes());
    h.update([desc.scope]);
    for i in 0..super::format::B {
        let ordinal = u64::from_le_bytes(ords_raw[i * 8..(i + 1) * 8].try_into().unwrap());
        let seal: [u8; 32] = seals_raw[i * 32..(i + 1) * 32].try_into().unwrap();
        h.update(ordinal.to_le_bytes());
        h.update(seal);
        match names[i] {
            None => need(ordinal == 0 && seal == [0; 32], "empty ord cell")?,
            Some(name) => {
                need(ordinal != 0, "zero ordinal")?;
                need(
                    ord_seal(desc.scope, desc.id, i as u8, &name, ordinal) == seal,
                    "ord seal",
                )?;
                out[i] = Some(ordinal);
            }
        }
    }
    let digest: [u8; 32] = h.finalize().into();
    need(digest == desc.ords, "ord lane digest")?;
    Ok(out)
}

pub fn read_tape_raw(dir: &Path, ordinal: u64) -> Result<([u8; ANSWER], [u8; 32])> {
    need(ordinal != 0, "tape ordinal")?;
    let mut record = [0u8; ANSWER];
    let mut seal = [0u8; 32];
    read_at(&tape_path(dir), (ordinal - 1) * ANSWER as u64, &mut record)?;
    read_at(&tape_seal_path(dir), (ordinal - 1) * 32, &mut seal)?;
    need(seal == tape_seal(ordinal, &record), "tape seal")?;
    Ok((record, seal))
}

pub fn tape_lengths(dir: &Path) -> Result<(u64, u64)> {
    let records = fs::metadata(tape_path(dir)).map_err(|_| "miss-tape")?.len();
    let seals = fs::metadata(tape_seal_path(dir))
        .map_err(|_| "miss-tape-seal")?
        .len();
    need(records % ANSWER as u64 == 0, "tape width")?;
    need(seals % 32 == 0, "tape seal width")?;
    Ok((records / ANSWER as u64, seals / 32))
}

pub fn truncate_tape(dir: &Path, records: u64, m: &mut Meter) -> Result<()> {
    let record_len = records * ANSWER as u64;
    let seal_len = records * 32;
    for (path, len) in [
        (tape_path(dir), record_len),
        (tape_seal_path(dir), seal_len),
    ] {
        let file = OpenOptions::new()
            .write(true)
            .open(&path)
            .map_err(|_| "miss-tape")?;
        let old = file.metadata().map_err(|_| "tape stat")?.len();
        need(old >= len, "missing old tape")?;
        file.set_len(len).map_err(|_| "truncate")?;
        m.tape_truncated_bytes += old - len;
        file.sync_all().map_err(|_| "truncate sync")?;
    }
    Ok(())
}

#[derive(Debug)]
pub struct Store {
    pub dir: PathBuf,
    pub gate: Gate,
}

impl Store {
    pub fn create(dir: &Path, m: &mut Meter) -> Result<Self> {
        need(!dir.try_exists().map_err(|_| "store path")?, "store exists")?;
        fs::create_dir_all(dir.join("leaves")).map_err(|_| "dir create")?;
        for path in [tape_path(dir), tape_seal_path(dir)] {
            if !path.exists() {
                let f = File::create(&path).map_err(|_| "tape create")?;
                f.sync_all().map_err(|_| "tape sync")?;
            }
        }
        let sel = Selector::empty();
        let selected = write_selector_atomic(dir, &sel, m)?;
        Ok(Self {
            dir: dir.to_path_buf(),
            gate: Gate::fresh(dir, selected),
        })
    }

    pub fn open(dir: &Path, gate: &Gate, m: &mut Meter) -> Result<(Self, Recovery)> {
        let (sel, selected) = selector_get(dir, m)?;
        gate.pin(dir, selected)?;
        let recovery = if let Some(pin) = gate.staged() {
            let result = super::journal::recover(dir, pin, m)?;
            gate.journal(None);
            result
        } else {
            Recovery::Clean
        };
        let store = Self {
            dir: dir.to_path_buf(),
            gate: gate.clone(),
        };
        store.ensure_clean()?;
        need(tape_lengths(dir)? == (sel.through, sel.through), "tape cut")?;
        Ok((store, recovery))
    }

    pub fn ensure_clean(&self) -> Result<()> {
        need(
            self.gate.staged().is_none()
                && !journal_path(&self.dir)
                    .try_exists()
                    .map_err(|_| "journal stat")?,
            "dirty",
        )
    }

    pub fn selector(&self, m: &mut Meter) -> Result<(Selector, [u8; 32])> {
        self.ensure_clean()?;
        let (s, d) = selector_get(&self.dir, m)?;
        self.gate.pin(&self.dir, d)?;
        Ok((s, d))
    }

    pub fn write_journal(&self, journal: &Journal, m: &mut Meter) -> Result<()> {
        let pin = super::journal::write_journal(&self.dir, journal, m)?;
        self.gate.journal(Some(pin));
        Ok(())
    }
}
