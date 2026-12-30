//! Metered owner COW files, sealed tape, projection proofs and recovery.
use super::format::{ANSWER, Prefix, Result, need, tape_seal};
use super::gate::{Gate, Meter, OwnerPin, Reader, Recovery, Writer};
use super::owner::{chunk_hash, decode_owner_file, log_chunks, node_hash, node_offset};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReadKind {
    Header,
    Name,
    Position,
}

pub struct Store {
    pub dir: PathBuf,
    pub gate: Gate,
}

fn tape_path(dir: &Path) -> PathBuf {
    dir.join("tape.bin")
}
fn tape_seal_path(dir: &Path) -> PathBuf {
    dir.join("tape.seal")
}

pub fn owner_filename(prefix: Prefix, generation: u64) -> String {
    format!(
        "o-{:02}-{:08x}-{:016x}.bin",
        prefix.scope, prefix.high, generation
    )
}

fn io<T>(result: std::io::Result<T>, error: &'static str) -> Result<T> {
    result.map_err(|_| error)
}

fn read_at_file(path: &Path, offset: u64, buf: &mut [u8]) -> Result<()> {
    let file = io(File::open(path), "miss-file")?;
    io(file.read_exact_at(buf, offset), "short-read")
}

fn write_at_sync(path: &Path, offset: u64, buf: &[u8]) -> Result<()> {
    let file = io(OpenOptions::new().write(true).open(path), "miss-file")?;
    io(file.write_all_at(buf, offset), "short-write")?;
    io(file.sync_all(), "file sync")
}

fn truncate_file(path: &Path, target: u64, m: &mut Meter) -> Result<()> {
    let file = io(OpenOptions::new().write(true).open(path), "miss-file")?;
    let len = io(file.metadata(), "miss-file")?.len();
    need(len >= target, "missing prior tape")?;
    if len > target {
        io(file.set_len(target), "truncate")?;
        io(file.sync_all(), "truncate sync")?;
        m.tape_truncated_bytes += len - target;
    }
    Ok(())
}

impl Store {
    pub fn create(dir: &Path, _m: &mut Meter) -> Result<Self> {
        need(!io(dir.try_exists(), "store stat")?, "store exists")?;
        io(fs::create_dir_all(dir), "create dir")?;
        for path in [tape_path(dir), tape_seal_path(dir)] {
            let file = io(File::create_new(path), "create tape")?;
            io(file.sync_all(), "tape sync")?;
        }
        io(File::open(dir).and_then(|d| d.sync_all()), "dir sync")?;
        let gate = Gate::fresh(dir);
        Ok(Self {
            dir: dir.to_path_buf(),
            gate,
        })
    }
    pub fn open(dir: &Path, gate: &Gate, m: &mut Meter) -> Result<(Self, Recovery)> {
        need(gate.dir() == dir, "foreign gate")?;
        let store = Self {
            dir: dir.to_path_buf(),
            gate: gate.clone(),
        };
        let recovery = store.recover(m)?;
        need(
            store.tape_lengths()? == (gate.through(), gate.through()),
            "tape cut",
        )?;
        Ok((store, recovery))
    }
    pub fn ensure_clean(&self) -> Result<()> {
        need(!self.gate.dirty(), "dirty")
    }
    pub fn open_reader(&self, gate: &Gate, _m: &mut Meter) -> Result<Reader> {
        need(self.gate.same(gate) && gate.allowed(), "denied")?;
        self.ensure_clean()?;
        Ok(Reader {
            generation: gate.generation(),
            policy: gate.policy(),
        })
    }
    pub fn open_writer(&self, gate: &Gate, _m: &mut Meter) -> Result<Writer> {
        need(self.gate.same(gate) && gate.allowed(), "denied")?;
        self.ensure_clean()?;
        Ok(Writer {
            generation: gate.generation(),
            policy: gate.policy(),
        })
    }
    pub fn check_pin(&self, gate: &Gate, reader: &Reader, _m: &mut Meter) -> Result<()> {
        need(self.gate.same(gate), "foreign gate")?;
        gate.check_reader(reader)?;
        self.ensure_clean()
    }
    pub fn check_writer(&self, gate: &Gate, writer: &Writer, _m: &mut Meter) -> Result<()> {
        need(self.gate.same(gate), "foreign gate")?;
        gate.check_writer(writer)?;
        self.ensure_clean()
    }
    pub fn owner_path(&self, pin: &OwnerPin) -> PathBuf {
        self.dir.join(&pin.name)
    }
    pub fn load_owner_full(
        &self,
        pin: &OwnerPin,
        m: &mut Meter,
        validation: bool,
    ) -> Result<super::format::Owner> {
        let raw = fs::read(self.owner_path(pin)).map_err(|_| "miss-owner")?;
        if validation {
            m.validation_owner_reads += 1;
            m.validation_read_bytes += raw.len() as u64;
        } else {
            m.owner_reads += 1;
            m.owner_read_bytes += raw.len() as u64;
        }
        need(raw.len() as u64 == pin.bytes, "owner-length")?;
        let owner = decode_owner_file(&raw, &pin.digest, pin.chunks)?;
        need(owner.generation == pin.generation, "owner-generation")?;
        Ok(owner)
    }
    pub fn read_verified(
        &self,
        pin: &OwnerPin,
        reads: &[(usize, ReadKind)],
        m: &mut Meter,
    ) -> Result<BTreeMap<usize, [u8; 8]>> {
        let file = io(File::open(self.owner_path(pin)), "miss-owner")?;
        need(
            io(file.metadata(), "owner stat")?.len() == pin.bytes,
            "owner-length",
        )?;
        let mut out = BTreeMap::new();
        let mut frontier = BTreeMap::new();
        for &(idx, kind) in reads {
            need(idx < pin.chunks as usize, "chunk range")?;
            let mut chunk = [0u8; 8];
            io(
                file.read_exact_at(&mut chunk, idx as u64 * 8),
                "short-owner",
            )?;
            match kind {
                ReadKind::Header => m.header_read_bytes += 8,
                ReadKind::Name => {
                    m.name_lines_read += 1;
                    m.name_line_bytes += 8;
                }
                ReadKind::Position => {
                    m.position_lines_read += 1;
                    m.position_line_bytes += 8;
                }
            }
            frontier.insert(idx as u32, chunk_hash(&chunk));
            out.insert(idx, chunk);
        }
        // Combine requested siblings locally, never read their proof twice.
        for level in 0..log_chunks(pin.chunks) {
            let mut parents = BTreeMap::new();
            while let Some((cur, hash)) = frontier.pop_first() {
                let sibling = if let Some(peer) = frontier.remove(&(cur ^ 1)) {
                    peer
                } else {
                    let mut sibling = [0; 32];
                    io(
                        file.read_exact_at(&mut sibling, node_offset(pin.chunks, level, cur ^ 1)),
                        "short-tree",
                    )?;
                    m.proof_reads += 1;
                    m.proof_read_bytes += 32;
                    sibling
                };
                let parent = if cur & 1 == 0 {
                    node_hash(&hash, &sibling)
                } else {
                    node_hash(&sibling, &hash)
                };
                parents.insert(cur >> 1, parent);
            }
            frontier = parents;
        }
        need(frontier.get(&0) == Some(&pin.digest), "owner-proof")?;
        m.unshared_proof_bytes += reads.len() as u64 * u64::from(log_chunks(pin.chunks)) * 32;
        Ok(out)
    }
    pub fn read_tape(
        &self,
        gate: &Gate,
        ordinal: u64,
        m: &mut Meter,
    ) -> Result<super::codec::Capsule> {
        need(gate.same(&self.gate), "foreign gate")?;
        let pin = gate.tape_pin(ordinal).ok_or("tape-pin")?;
        let mut record = [0u8; ANSWER];
        read_at_file(
            &tape_path(&self.dir),
            (ordinal - 1) * ANSWER as u64,
            &mut record,
        )
        .map_err(|_| "miss-tape")?;
        m.tape_reads += 1;
        m.tape_read_bytes += ANSWER as u64;
        let mut seal = [0u8; 32];
        read_at_file(&tape_seal_path(&self.dir), (ordinal - 1) * 32, &mut seal)
            .map_err(|_| "miss-tape-seal")?;
        m.proof_reads += 1;
        m.proof_read_bytes += 32;
        need(tape_seal(ordinal, &record) == seal, "tape-seal")?;
        need(seal == pin, "tape-binding")?;
        Ok(super::format::Answer::decode(&record)?.capsule(ordinal))
    }
    pub fn write_owner(&self, pin: &OwnerPin, raw: &[u8], m: &mut Meter) -> Result<()> {
        let path = self.owner_path(pin);
        let mut file = io(
            OpenOptions::new().write(true).create_new(true).open(&path),
            "occupied-owner",
        )?;
        io(file.write_all(raw), "owner write")?;
        io(file.sync_all(), "owner sync")?;
        io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
        let read = fs::read(&path).map_err(|_| "owner readback")?;
        need(read == raw, "owner readback")?;
        m.owner_writes += 1;
        m.owner_write_bytes += raw.len() as u64;
        m.owner_readback_bytes += read.len() as u64;
        Ok(())
    }
    pub fn retire_owner(&self, pin: &OwnerPin, m: &mut Meter) -> Result<()> {
        let path = self.owner_path(pin);
        let len = fs::metadata(&path).map_err(|_| "miss-old")?.len();
        fs::remove_file(&path).map_err(|_| "retire")?;
        io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
        m.retired_files += 1;
        m.retired_bytes += len;
        Ok(())
    }
    pub fn tape_lengths(&self) -> Result<(u64, u64)> {
        let records = fs::metadata(tape_path(&self.dir))
            .map_err(|_| "miss-tape")?
            .len();
        let seals = fs::metadata(tape_seal_path(&self.dir))
            .map_err(|_| "miss-seal")?
            .len();
        need(
            records.is_multiple_of(ANSWER as u64) && seals.is_multiple_of(32),
            "partial tape",
        )?;
        Ok((records / ANSWER as u64, seals / 32))
    }
    pub fn write_tape_append(
        &self,
        ordinal: u64,
        record: &[u8; ANSWER],
        seal: &[u8; 32],
        m: &mut Meter,
    ) -> Result<()> {
        need(
            ordinal != 0 && ordinal <= u64::MAX / ANSWER as u64,
            "file range",
        )?;
        write_at_sync(&tape_path(&self.dir), (ordinal - 1) * ANSWER as u64, record)?;
        write_at_sync(&tape_seal_path(&self.dir), (ordinal - 1) * 32, seal)?;
        let mut read_record = [0u8; ANSWER];
        let mut read_seal = [0u8; 32];
        read_at_file(
            &tape_path(&self.dir),
            (ordinal - 1) * ANSWER as u64,
            &mut read_record,
        )?;
        read_at_file(
            &tape_seal_path(&self.dir),
            (ordinal - 1) * 32,
            &mut read_seal,
        )?;
        need(
            read_record == *record && read_seal == *seal,
            "tape readback",
        )?;
        m.tape_writes += 1;
        m.tape_write_bytes += (ANSWER + 32) as u64;
        m.tape_readback_bytes += (ANSWER + 32) as u64;
        Ok(())
    }
    fn recover(&self, m: &mut Meter) -> Result<Recovery> {
        let Some(staged) = self.gate.staged() else {
            need(!self.gate.dirty(), "dirty-no-staged")?;
            return Ok(Recovery::Clean);
        };
        if !staged.committed {
            let through = self.gate.through();
            truncate_file(&tape_path(&self.dir), through * ANSWER as u64, m)?;
            truncate_file(&tape_seal_path(&self.dir), through * 32, m)?;
            let path = self.dir.join(&staged.new.name);
            if io(path.try_exists(), "stat abandoned")? {
                let len = fs::metadata(&path).map_err(|_| "stat abandoned")?.len();
                fs::remove_file(&path).map_err(|_| "abandon new")?;
                io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
                m.abandoned_files += 1;
                m.abandoned_bytes += len;
            }
            self.gate.rollback_clean();
            m.recovery_rollbacks += 1;
            return Ok(Recovery::RolledBack);
        }
        let end = self.gate.through();
        need(self.tape_lengths()? == (end, end), "tape cut")?;
        let path = self.dir.join(&staged.new.name);
        let raw = fs::read(&path).map_err(|_| "miss-selected")?;
        m.recovery_read_bytes += raw.len() as u64;
        need(raw.len() as u64 == staged.new.bytes, "selected length")?;
        let owner = decode_owner_file(&raw, &staged.new.digest, staged.new.chunks)?;
        need(owner.prefix() == staged.prefix, "selected prefix")?;
        need(
            owner.generation == staged.new.generation,
            "selected generation",
        )?;
        if let Some((ordinal, seal)) = staged.tape {
            need(
                ordinal == end && self.gate.tape_pin(ordinal) == Some(seal),
                "tape-pin",
            )?;
        }
        let mut checked = Meter::default();
        let result = self.read_tape(&self.gate, end, &mut checked);
        m.recovery_read_bytes += checked.tape_read_bytes + checked.proof_read_bytes;
        result?;
        if let Some(old) = staged.old {
            let old_path = self.dir.join(&old.name);
            if io(old_path.try_exists(), "stat old")? {
                self.retire_owner(&old, m)?;
            }
        }
        self.gate.finish_clean();
        m.recovery_validations += 1;
        Ok(Recovery::ValidatedAfter)
    }
}

pub fn reserve(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    count: u8,
    m: &mut Meter,
) -> Result<()> {
    store.check_writer(gate, writer, m)?;
    writer.generation = gate.reserve(count)?;
    m.admission_reserves += 1;
    Ok(())
}

pub fn release(
    store: &Store,
    gate: &Gate,
    writer: &mut Writer,
    count: u8,
    m: &mut Meter,
) -> Result<()> {
    store.check_writer(gate, writer, m)?;
    writer.generation = gate.release(count)?;
    m.admission_releases += 1;
    Ok(())
}
