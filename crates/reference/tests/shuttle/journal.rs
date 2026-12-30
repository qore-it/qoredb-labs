//! Bounded before-image journal and restart rollback/validation.
use super::files::{
    Meter, Recovery, decode_leaf, journal_path, journal_tmp_path, leaf_path, read_at,
    read_tape_raw, selector_get, selector_tmp_path, sync_dir, tape_lengths, truncate_tape,
    write_at_sync,
};
use super::format::{
    ANSWER, LEAF_NAMES, LEAF_NSEALS, LEAF_ORDS, LEAF_OSEALS, MAX_CHANGES, MAX_JOURNAL, Result,
    Selector, need, sha256,
};
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

const JOURNAL_MAGIC: &[u8; 8] = b"QSHUTJRN";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CellChange {
    pub leaf: u32,
    pub slot: u8,
    pub lane: u8,
    pub before: [u8; 16],
    pub before_len: u8,
    pub before_seal: [u8; 32],
    pub after: [u8; 16],
    pub after_len: u8,
    pub after_seal: [u8; 32],
}

impl CellChange {
    pub fn value_len(&self) -> usize {
        usize::from(self.before_len)
    }

    pub fn value_offset(&self) -> u64 {
        match self.lane {
            0 => (LEAF_NAMES + usize::from(self.slot) * 16) as u64,
            1 => (LEAF_ORDS + usize::from(self.slot) * 8) as u64,
            _ => 0,
        }
    }

    pub fn seal_offset(&self) -> u64 {
        match self.lane {
            0 => (LEAF_NSEALS + usize::from(self.slot) * 32) as u64,
            1 => (LEAF_OSEALS + usize::from(self.slot) * 32) as u64,
            _ => 0,
        }
    }

    pub fn before_value(&self) -> &[u8] {
        &self.before[..self.value_len()]
    }

    pub fn after_value(&self) -> &[u8] {
        &self.after[..usize::from(self.after_len)]
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Journal {
    pub before_selector: [u8; 32],
    pub after_selector: [u8; 32],
    pub new_leaf: Option<(u32, [u8; 32])>,
    pub old_tape_len: u64,
    pub new_tape_len: u64,
    pub new_record: [u8; ANSWER],
    pub new_seal: [u8; 32],
    pub changes: Vec<CellChange>,
}

impl Journal {
    fn encode(&self) -> Result<Vec<u8>> {
        need(self.changes.len() <= MAX_CHANGES, "journal changes")?;
        need(self.new_tape_len == self.old_tape_len + 1, "journal tape")?;
        let mut out = Vec::new();
        out.extend_from_slice(JOURNAL_MAGIC);
        out.extend_from_slice(&self.before_selector);
        out.extend_from_slice(&self.after_selector);
        match self.new_leaf {
            Some((id, digest)) => {
                out.push(1);
                out.extend_from_slice(&id.to_le_bytes());
                out.extend_from_slice(&digest);
            }
            None => {
                out.push(0);
                out.extend_from_slice(&0u32.to_le_bytes());
                out.extend_from_slice(&[0; 32]);
            }
        }
        out.extend_from_slice(&self.old_tape_len.to_le_bytes());
        out.extend_from_slice(&self.new_tape_len.to_le_bytes());
        out.extend_from_slice(&self.new_record);
        out.extend_from_slice(&self.new_seal);
        out.extend_from_slice(&(self.changes.len() as u16).to_le_bytes());
        for c in &self.changes {
            need(
                matches!(c.lane, 0 | 1)
                    && c.slot < super::format::B as u8
                    && c.before_len == (if c.lane == 0 { 16 } else { 8 })
                    && c.after_len == c.before_len,
                "journal cell",
            )?;
            out.extend_from_slice(&c.leaf.to_le_bytes());
            out.push(c.slot);
            out.push(c.lane);
            out.push(c.before_len);
            out.extend_from_slice(&c.before);
            out.extend_from_slice(&c.before_seal);
            out.push(c.after_len);
            out.extend_from_slice(&c.after);
            out.extend_from_slice(&c.after_seal);
        }
        need(out.len() <= MAX_JOURNAL, "journal cap")?;
        Ok(out)
    }

    fn decode(raw: &[u8]) -> Result<Self> {
        need(
            raw.len() <= MAX_JOURNAL
                && raw.len() >= 8 + 32 + 32 + 1 + 4 + 32 + 8 + 8 + ANSWER + 32 + 2,
            "journal short",
        )?;
        need(&raw[..8] == JOURNAL_MAGIC, "journal magic")?;
        let mut at = 8usize;
        let mut take = |n: usize| -> Result<&[u8]> {
            let end = at.checked_add(n).ok_or("journal width")?;
            let out = raw.get(at..end).ok_or("journal width")?;
            at = end;
            Ok(out)
        };
        let before_selector = take(32)?.try_into().unwrap();
        let after_selector = take(32)?.try_into().unwrap();
        let flag = take(1)?[0];
        let id = u32::from_le_bytes(take(4)?.try_into().unwrap());
        let digest: [u8; 32] = take(32)?.try_into().unwrap();
        let new_leaf = match flag {
            0 => {
                need(id == 0 && digest == [0; 32], "journal leaf flag")?;
                None
            }
            1 => {
                need(id != 0, "journal leaf id")?;
                Some((id, digest))
            }
            _ => return Err("journal leaf flag"),
        };
        let old_tape_len = u64::from_le_bytes(take(8)?.try_into().unwrap());
        let new_tape_len = u64::from_le_bytes(take(8)?.try_into().unwrap());
        need(new_tape_len == old_tape_len + 1, "journal tape")?;
        let new_record = take(ANSWER)?.try_into().unwrap();
        let new_seal: [u8; 32] = take(32)?.try_into().unwrap();
        let count = usize::from(u16::from_le_bytes(take(2)?.try_into().unwrap()));
        need(count <= MAX_CHANGES, "journal changes")?;
        let mut changes = Vec::with_capacity(count);
        for _ in 0..count {
            let leaf = u32::from_le_bytes(take(4)?.try_into().unwrap());
            let slot = take(1)?[0];
            let lane = take(1)?[0];
            let before_len = take(1)?[0];
            let before: [u8; 16] = take(16)?.try_into().unwrap();
            let before_seal: [u8; 32] = take(32)?.try_into().unwrap();
            let after_len = take(1)?[0];
            let after: [u8; 16] = take(16)?.try_into().unwrap();
            let after_seal: [u8; 32] = take(32)?.try_into().unwrap();
            need(
                matches!(lane, 0 | 1)
                    && slot < super::format::B as u8
                    && before_len == after_len
                    && before_len == (if lane == 0 { 16 } else { 8 })
                    && leaf != 0,
                "journal cell",
            )?;
            changes.push(CellChange {
                leaf,
                slot,
                lane,
                before,
                before_len,
                before_seal,
                after,
                after_len,
                after_seal,
            });
        }
        need(at == raw.len(), "journal trailing")?;
        need(before_selector != after_selector, "journal selectors")?;
        Ok(Self {
            before_selector,
            after_selector,
            new_leaf,
            old_tape_len,
            new_tape_len,
            new_record,
            new_seal,
            changes,
        })
    }
}

pub(super) fn write_journal(dir: &Path, journal: &Journal, m: &mut Meter) -> Result<[u8; 32]> {
    let payload = journal.encode()?;
    let digest = sha256(&payload);
    let mut raw = payload;
    raw.extend_from_slice(&digest);
    let tmp = journal_tmp_path(dir);
    let _ = fs::remove_file(&tmp);
    let mut f = File::create(&tmp).map_err(|_| "journal temp")?;
    f.write_all(&raw).map_err(|_| "journal write")?;
    f.sync_all().map_err(|_| "journal sync")?;
    let read = fs::read(&tmp).map_err(|_| "journal readback")?;
    need(read == raw, "journal readback")?;
    fs::rename(&tmp, journal_path(dir)).map_err(|_| "journal install")?;
    sync_dir(dir)?;
    m.journal_write_bytes += raw.len() as u64;
    m.journal_readback_bytes += read.len() as u64;
    Ok(digest)
}

fn read_journal(dir: &Path, pin: [u8; 32], m: &mut Meter) -> Result<Journal> {
    let raw = fs::read(journal_path(dir)).map_err(|_| "miss-journal")?;
    m.journal_read_bytes += raw.len() as u64;
    need(
        raw.len() > 32 && raw.len() <= MAX_JOURNAL + 32,
        "journal width",
    )?;
    let split = raw.len() - 32;
    let digest: [u8; 32] = raw[split..].try_into().unwrap();
    need(pin == digest, "journal pin")?;
    need(sha256(&raw[..split]) == digest, "journal digest")?;
    Journal::decode(&raw[..split])
}

pub fn remove_journal(dir: &Path, m: &mut Meter) -> Result<()> {
    let len = fs::metadata(journal_path(dir))
        .map_err(|_| "journal missing")?
        .len();
    fs::remove_file(journal_path(dir)).map_err(|_| "journal remove")?;
    m.retired_files += 1;
    m.retired_bytes += len;
    sync_dir(dir)
}

pub(super) fn recover(dir: &Path, pin: [u8; 32], m: &mut Meter) -> Result<Recovery> {
    let journal = read_journal(dir, pin, m)?;
    let (selected_selector, selected_digest) = selector_get(dir, m)?;
    if selected_digest == journal.before_selector {
        rollback(dir, &journal, m)?;
        m.recovery_rollbacks += 1;
        Ok(Recovery::RolledBack)
    } else if selected_digest == journal.after_selector {
        validate_recovered(dir, &journal, &selected_selector, m)
            .map_err(|_| "after-selector-invalid")?;
        remove_journal(dir, m)?;
        m.recovery_validations += 1;
        Ok(Recovery::ValidatedAfter)
    } else {
        Err("journal-selector-mismatch")
    }
}

fn rollback(dir: &Path, journal: &Journal, m: &mut Meter) -> Result<()> {
    for c in &journal.changes {
        let path = leaf_path(dir, c.leaf);
        let before = c.before_value();
        write_at_sync(&path, c.value_offset(), before)?;
        write_at_sync(&path, c.seal_offset(), &c.before_seal)?;
        let mut read = vec![0u8; before.len()];
        read_at(&path, c.value_offset(), &mut read)?;
        need(read.as_slice() == before, "rollback value")?;
        let mut seal = [0u8; 32];
        read_at(&path, c.seal_offset(), &mut seal)?;
        need(seal == c.before_seal, "rollback seal")?;
        m.recovery_write_bytes += (before.len() + 32) as u64;
        m.recovery_readback_bytes += (before.len() + 32) as u64;
    }
    if let Some((id, _)) = journal.new_leaf {
        let path = leaf_path(dir, id);
        if let Ok(meta) = fs::metadata(&path) {
            let len = meta.len();
            fs::remove_file(&path).map_err(|_| "rollback leaf")?;
            m.abandoned_files += 1;
            m.abandoned_bytes += len;
        }
        sync_dir(&dir.join("leaves"))?;
    }
    truncate_tape(dir, journal.old_tape_len, m)?;
    let tmp = selector_tmp_path(dir);
    if let Ok(meta) = fs::metadata(&tmp) {
        let len = meta.len();
        fs::remove_file(&tmp).map_err(|_| "rollback selector temp")?;
        m.abandoned_files += 1;
        m.abandoned_bytes += len;
    }
    remove_journal(dir, m)?;
    Ok(())
}

fn validate_recovered(dir: &Path, journal: &Journal, sel: &Selector, m: &mut Meter) -> Result<()> {
    for c in &journal.changes {
        let path = leaf_path(dir, c.leaf);
        let after = c.after_value();
        let mut read = vec![0u8; after.len()];
        read_at(&path, c.value_offset(), &mut read)?;
        need(read.as_slice() == after, "after-selector value")?;
        let mut seal = [0u8; 32];
        read_at(&path, c.seal_offset(), &mut seal)?;
        need(seal == c.after_seal, "after-selector seal")?;
        m.recovery_read_bytes += (after.len() + 32) as u64;
    }
    if let Some((id, digest)) = journal.new_leaf {
        let raw = fs::read(leaf_path(dir, id)).map_err(|_| "after-selector leaf")?;
        m.recovery_read_bytes += raw.len() as u64;
        need(sha256(&raw) == digest, "after-selector new leaf digest")?;
        let desc = sel
            .leaves
            .iter()
            .find(|d| d.id == id)
            .ok_or("after-selector desc")?;
        let _ = decode_leaf(&raw, desc)?;
    }
    let (records, seals) = tape_lengths(dir)?;
    need(
        records == journal.new_tape_len && seals == journal.new_tape_len,
        "after-selector tape length",
    )?;
    let (record, seal) = read_tape_raw(dir, journal.new_tape_len)?;
    m.recovery_read_bytes += (ANSWER + 32) as u64;
    need(
        record == journal.new_record && seal == journal.new_seal,
        "after-selector tape",
    )?;
    Ok(())
}
