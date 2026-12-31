//! Metered immutable pivot/residual files, sealed tape and interrupted recovery.
use super::codec::Capsule;
use super::format::{
    ANSWER, FileKind, FilePin, PinnedFile, PivotFile, Prefix, RES_HEADER, ResidualFile, Result,
    SLOT_BYTES, need, sha256, tape_seal,
};
use super::gate::{Gate, Meter, Reader, Recovery, Writer};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Lookup,
    Derivation,
    Validation,
}

pub struct Store {
    pub dir: PathBuf,
    pub gate: Gate,
}

fn io<T>(result: std::io::Result<T>, error: &'static str) -> Result<T> {
    result.map_err(|_| error)
}

fn tape_path(dir: &Path) -> PathBuf {
    dir.join("tape.bin")
}
fn seal_path(dir: &Path) -> PathBuf {
    dir.join("tape.seal")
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
        for path in [tape_path(dir), seal_path(dir)] {
            let file = io(File::create_new(path), "create tape")?;
            io(file.sync_all(), "tape sync")?;
        }
        io(File::open(dir).and_then(|d| d.sync_all()), "dir sync")?;
        Ok(Self {
            dir: dir.to_path_buf(),
            gate: Gate::fresh(dir),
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
    pub fn path(&self, pin: &FilePin) -> PathBuf {
        self.dir.join(&pin.name)
    }
    fn safe_name(name: &str) -> bool {
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
    }
    pub fn read_pivot(
        &self,
        pin: &FilePin,
        prefix: Prefix,
        id: u16,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<PivotFile> {
        need(Self::safe_name(&pin.name), "bad-name")?;
        let raw = fs::read(self.path(pin)).map_err(|_| "miss-pivot")?;
        match phase {
            Phase::Lookup => {
                m.lookup_pivot_reads += 1;
                m.lookup_pivot_bytes += raw.len() as u64;
            }
            Phase::Derivation => {
                m.deriv_pivot_reads += 1;
                m.deriv_pivot_bytes += raw.len() as u64;
            }
            Phase::Validation => {
                m.validation_pivot_reads += 1;
                m.validation_read_bytes += raw.len() as u64;
            }
        }
        need(raw.len() as u64 == pin.bytes, "pivot-length")?;
        need(sha256(&raw) == pin.digest, "pivot-proof")?;
        need(raw.len() == super::format::PIVOT_BYTES, "pivot-length")?;
        let file = PivotFile::decode(&raw)?;
        need(
            file.scope == prefix.scope
                && file.high == prefix.high
                && file.id == id
                && file.generation == pin.generation,
            "pivot-binding",
        )?;
        Ok(file)
    }
    pub fn read_residual(
        &self,
        pin: &FilePin,
        prefix: Prefix,
        id: u16,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<ResidualFile> {
        need(Self::safe_name(&pin.name), "bad-name")?;
        let raw = fs::read(self.path(pin)).map_err(|_| "miss-residual")?;
        match phase {
            Phase::Lookup => {
                m.lookup_residual_reads += 1;
                m.lookup_residual_bytes += raw.len() as u64;
            }
            Phase::Derivation => {
                m.deriv_residual_reads += 1;
                m.deriv_residual_bytes += raw.len() as u64;
            }
            Phase::Validation => {
                m.validation_residual_reads += 1;
                m.validation_read_bytes += raw.len() as u64;
            }
        }
        need(raw.len() as u64 == pin.bytes, "residual-length")?;
        need(sha256(&raw) == pin.digest, "residual-proof")?;
        need(
            pin.bytes >= RES_HEADER as u64 + SLOT_BYTES as u64,
            "residual-length",
        )?;
        let count = (pin.bytes as usize - RES_HEADER) / SLOT_BYTES;
        need(
            pin.bytes as usize == RES_HEADER + count * SLOT_BYTES,
            "residual-length",
        )?;
        let file = ResidualFile::decode(&raw)?;
        need(file.slots.len() == count, "residual-length")?;
        need(
            file.scope == prefix.scope
                && file.high == prefix.high
                && file.id == id
                && file.generation == pin.generation,
            "residual-binding",
        )?;
        Ok(file)
    }
    pub fn read_tape(&self, gate: &Gate, ordinal: u64, m: &mut Meter) -> Result<Capsule> {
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
        read_at_file(&seal_path(&self.dir), (ordinal - 1) * 32, &mut seal)
            .map_err(|_| "miss-tape-seal")?;
        m.proof_reads += 1;
        m.proof_read_bytes += 32;
        need(tape_seal(ordinal, &record) == seal, "tape-seal")?;
        need(seal == pin, "tape-binding")?;
        Ok(super::format::Answer::decode(&record)?.capsule(ordinal))
    }
    pub fn write_file(&self, file: &PinnedFile, raw: &[u8], m: &mut Meter) -> Result<()> {
        need(
            raw.len() as u64 == file.pin.bytes && sha256(raw) == file.pin.digest,
            "staged-file",
        )?;
        let path = self.path(&file.pin);
        let mut handle = io(
            OpenOptions::new().write(true).create_new(true).open(&path),
            "occupied-file",
        )?;
        io(handle.write_all(raw), "file write")?;
        io(handle.sync_all(), "file sync")?;
        io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
        let read = fs::read(&path).map_err(|_| "file readback")?;
        need(read == raw, "file readback")?;
        match file.kind {
            FileKind::Pivot => {
                m.pivot_writes += 1;
                m.pivot_write_bytes += raw.len() as u64;
                m.pivot_readback_bytes += read.len() as u64;
            }
            FileKind::Residual => {
                m.residual_writes += 1;
                m.residual_write_bytes += raw.len() as u64;
                m.residual_readback_bytes += read.len() as u64;
            }
        }
        Ok(())
    }
    pub fn retire_pin(&self, pin: &FilePin, m: &mut Meter) -> Result<()> {
        let path = self.path(pin);
        let len = fs::metadata(&path).map_err(|_| "miss-old")?.len();
        need(len == pin.bytes, "old-length")?;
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
        let seals = fs::metadata(seal_path(&self.dir))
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
        write_at_sync(&seal_path(&self.dir), (ordinal - 1) * 32, seal)?;
        let mut read_record = [0u8; ANSWER];
        let mut read_seal = [0u8; 32];
        read_at_file(
            &tape_path(&self.dir),
            (ordinal - 1) * ANSWER as u64,
            &mut read_record,
        )?;
        read_at_file(&seal_path(&self.dir), (ordinal - 1) * 32, &mut read_seal)?;
        need(
            read_record == *record && read_seal == *seal,
            "tape readback",
        )?;
        m.tape_writes += 1;
        m.tape_write_bytes += (ANSWER + 32) as u64;
        m.tape_readback_bytes += (ANSWER + 32) as u64;
        Ok(())
    }
    fn validate_selected_file(&self, file: &PinnedFile, m: &mut Meter) -> Result<()> {
        let raw = fs::read(self.path(&file.pin)).map_err(|_| match file.kind {
            FileKind::Pivot => "miss-selected-pivot",
            FileKind::Residual => "miss-selected-residual",
        })?;
        m.recovery_read_bytes += raw.len() as u64;
        need(raw.len() as u64 == file.pin.bytes, "selected-length")?;
        need(sha256(&raw) == file.pin.digest, "selected-digest")?;
        let (scope, high, id, generation) = match file.kind {
            FileKind::Pivot => {
                let f = PivotFile::decode(&raw)?;
                (f.scope, f.high, f.id, f.generation)
            }
            FileKind::Residual => {
                let f = ResidualFile::decode(&raw)?;
                (f.scope, f.high, f.id, f.generation)
            }
        };
        need(
            scope == self.gate.staged().map_or(0, |s| s.prefix.scope)
                && high == self.gate.staged().map_or(0, |s| s.prefix.high)
                && id == file.leaf
                && generation == file.pin.generation,
            "selected-binding",
        )
    }
    fn recover(&self, m: &mut Meter) -> Result<Recovery> {
        let Some(staged) = self.gate.staged() else {
            need(!self.gate.dirty(), "dirty-no-staged")?;
            return Ok(Recovery::Clean);
        };
        if !staged.committed {
            let through = self.gate.through();
            truncate_file(&tape_path(&self.dir), through * ANSWER as u64, m)?;
            truncate_file(&seal_path(&self.dir), through * 32, m)?;
            let mut removed = false;
            for file in &staged.new_files {
                let path = self.path(&file.pin);
                if io(path.try_exists(), "stat abandoned")? {
                    let len = fs::metadata(&path).map_err(|_| "stat abandoned")?.len();
                    fs::remove_file(&path).map_err(|_| "abandon new")?;
                    m.abandoned_files += 1;
                    m.abandoned_bytes += len;
                    removed = true;
                }
            }
            if removed {
                io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
            }
            self.gate.rollback_clean();
            m.recovery_rollbacks += 1;
            return Ok(Recovery::RolledBack);
        }
        let end = self.gate.through();
        need(self.tape_lengths()? == (end, end), "tape cut")?;
        let selected = self.gate.route(staged.prefix).ok_or("missing route")?;
        super::format::validate_route(staged.prefix, &selected)?;
        let mut checked = 0;
        for leaf in selected {
            if !staged.new_files.iter().any(|f| f.leaf == leaf.id) {
                continue;
            }
            for (kind, pin) in [
                (FileKind::Pivot, Some(leaf.pivot_pin)),
                (FileKind::Residual, leaf.residual_pin),
            ] {
                let Some(pin) = pin else { continue };
                let f = PinnedFile {
                    kind,
                    leaf: leaf.id,
                    pin,
                };
                self.validate_selected_file(&f, m)?;
                if staged.new_files.contains(&f) {
                    checked += 1;
                }
            }
        }
        need(checked == staged.new_files.len(), "unselected file")?;
        for (ordinal, seal) in &staged.tape {
            let mut record = [0u8; ANSWER];
            let mut read_seal = [0u8; 32];
            read_at_file(
                &tape_path(&self.dir),
                (ordinal - 1) * ANSWER as u64,
                &mut record,
            )
            .map_err(|_| "miss-tape")?;
            read_at_file(&seal_path(&self.dir), (ordinal - 1) * 32, &mut read_seal)
                .map_err(|_| "miss-tape-seal")?;
            m.recovery_read_bytes += (ANSWER + 32) as u64;
            need(read_seal == *seal, "tape-seal")?;
            need(tape_seal(*ordinal, &record) == *seal, "tape-seal")?;
            need(self.gate.tape_pin(*ordinal) == Some(*seal), "tape-pin")?;
            super::format::Answer::decode(&record)?;
        }
        for pin in &staged.old_files {
            if io(self.path(pin).try_exists(), "stat old")? {
                self.retire_pin(pin, m)?;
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
