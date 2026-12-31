//! Metered immutable pages/routes/rules, sealed ordered tape and recovery.
use super::format::{
    ANSWER, FileKind, FilePin, High, MembershipPage, PAGE_BYTES, PageKind, PageRef, Result,
    RouteFile, RuleFile, SEAL, need, route_name, sha256,
};
use super::gate::{Gate, Meter, Recovery, Writer};
use super::recovery;
use super::tenon_format::{Answer, tape_seal};
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Phase {
    Lookup,
    Derivation,
    Validation,
    Cold,
}

pub struct Store {
    pub dir: PathBuf,
    pub gate: Gate,
    pub withheld: BTreeSet<High>,
}

fn io<T>(result: std::io::Result<T>, error: &'static str) -> Result<T> {
    result.map_err(|_| error)
}

pub(super) fn tape_path(dir: &Path) -> PathBuf {
    dir.join("tape.bin")
}

pub(super) fn seal_path(dir: &Path) -> PathBuf {
    dir.join("tape.seal")
}

pub(super) fn read_at_file(path: &Path, offset: u64, buf: &mut [u8]) -> Result<()> {
    let file = io(File::open(path), "miss-tape")?;
    io(file.read_exact_at(buf, offset), "short-read")
}

fn write_at_sync(path: &Path, offset: u64, buf: &[u8]) -> Result<()> {
    let file = io(OpenOptions::new().write(true).open(path), "miss-tape")?;
    io(file.write_all_at(buf, offset), "short-write")?;
    io(file.sync_all(), "file sync")
}

fn charge_phase(phase: Phase, bytes: u64, m: &mut Meter) {
    match phase {
        Phase::Derivation => {
            m.derivation_reads += 1;
            m.derivation_read_bytes += bytes;
        }
        Phase::Lookup => {
            m.lookup_reads += 1;
            m.lookup_read_bytes += bytes;
        }
        Phase::Validation => {
            m.validation_reads += 1;
            m.validation_read_bytes += bytes;
        }
        Phase::Cold => {
            m.cold_refill_reads += 1;
            m.cold_refill_bytes += bytes;
        }
    }
}

pub(super) fn safe_name(name: &str) -> Result<()> {
    need(
        !name.is_empty()
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_')),
        "bad-name",
    )
}

impl Store {
    pub fn create(dir: &Path, m: &mut Meter) -> Result<Self> {
        need(!io(dir.try_exists(), "store stat")?, "store exists")?;
        let _ = m;
        io(fs::create_dir_all(dir), "create dir")?;
        for path in [tape_path(dir), seal_path(dir)] {
            let file = io(File::create_new(path), "create tape")?;
            io(file.sync_all(), "tape sync")?;
        }
        io(File::open(dir).and_then(|d| d.sync_all()), "dir sync")?;
        Ok(Self {
            dir: dir.to_path_buf(),
            gate: Gate::fresh(dir),
            withheld: BTreeSet::new(),
        })
    }
    pub fn open(dir: &Path, gate: &Gate, m: &mut Meter) -> Result<(Self, Recovery)> {
        need(gate.dir() == dir, "foreign gate")?;
        let store = Self {
            dir: dir.to_path_buf(),
            gate: gate.clone(),
            withheld: BTreeSet::new(),
        };
        let recovery = recovery::recover(&store, m)?;
        need(
            store.tape_lengths()? == (gate.through(), gate.through()),
            "tape cut",
        )?;
        Ok((store, recovery))
    }
    pub fn ensure_clean(&self) -> Result<()> {
        need(!self.gate.dirty(), "dirty")
    }
    pub fn open_reader(&self, gate: &Gate, _m: &mut Meter) -> Result<super::gate::Reader> {
        need(self.gate.same(gate) && gate.allowed(), "denied")?;
        self.ensure_clean()?;
        Ok(super::gate::Reader {
            generation: gate.generation(),
            policy: gate.policy(),
        })
    }
    pub fn open_writer(&self, gate: &Gate, _m: &mut Meter) -> Result<super::gate::Writer> {
        need(self.gate.same(gate) && gate.allowed(), "denied")?;
        self.ensure_clean()?;
        Ok(super::gate::Writer {
            generation: gate.generation(),
            policy: gate.policy(),
        })
    }
    pub fn check_pin(
        &self,
        gate: &Gate,
        reader: &super::gate::Reader,
        _m: &mut Meter,
    ) -> Result<()> {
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
    fn withheld_ok(&self, arena: High, m: &mut Meter) -> Result<()> {
        if self.withheld.contains(&arena) {
            m.withheld_reads += 1;
            return Err("withheld");
        }
        Ok(())
    }
    pub fn read_route(
        &self,
        arena: High,
        pin: &FilePin,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<RouteFile> {
        safe_name(&pin.name)?;
        self.withheld_ok(arena, m)?;
        let raw = fs::read(self.path(pin)).map_err(|_| "miss-route")?;
        charge_phase(phase, raw.len() as u64, m);
        m.route_reads += 1;
        m.route_read_bytes += raw.len() as u64;
        m.proof_reads += 1;
        m.proof_read_bytes += 32;
        need(raw.len() as u64 == pin.bytes, "route-length")?;
        need(sha256(&raw) == pin.digest, "route-proof")?;
        let route = RouteFile::decode(&raw)?;
        need(route.arena == arena, "route-binding")?;
        need(
            pin.name == route_name(arena, route.generation),
            "route-binding",
        )?;
        route.validate()?;
        Ok(route)
    }
    pub fn read_rule(
        &self,
        arena: High,
        route: &RouteFile,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<RuleFile> {
        let pin = route.rule_pin();
        safe_name(&pin.name)?;
        self.withheld_ok(arena, m)?;
        let raw = fs::read(self.path(&pin)).map_err(|_| "miss-rules")?;
        charge_phase(phase, raw.len() as u64, m);
        m.rule_reads += 1;
        m.rule_read_bytes += raw.len() as u64;
        m.proof_reads += 1;
        m.proof_read_bytes += 32;
        need(raw.len() as u64 == pin.bytes, "rule-length")?;
        need(sha256(&raw) == pin.digest, "rule-proof")?;
        let rules = RuleFile::decode(&raw)?;
        need(rules.arena == arena, "rule-binding")?;
        need(
            rules.rules.len() == usize::from(route.rule_count),
            "rule-count",
        )?;
        route.validate_rules(&rules)?;
        Ok(rules)
    }
    pub fn read_page(
        &self,
        arena: High,
        page: &PageRef,
        expected: PageKind,
        phase: Phase,
        m: &mut Meter,
    ) -> Result<MembershipPage> {
        let pin = page.pin(arena);
        safe_name(&pin.name)?;
        self.withheld_ok(arena, m)?;
        let raw = fs::read(self.path(&pin)).map_err(|_| "miss-page")?;
        charge_phase(phase, raw.len() as u64, m);
        m.page_reads += 1;
        m.page_read_bytes += raw.len() as u64;
        m.proof_reads += 1;
        m.proof_read_bytes += 32;
        need(
            raw.len() == PAGE_BYTES && raw.len() as u64 == pin.bytes,
            "page-length",
        )?;
        need(sha256(&raw) == pin.digest, "page-proof")?;
        let decoded: &[u8; PAGE_BYTES] = raw.as_slice().try_into().map_err(|_| "page-length")?;
        let page_file = MembershipPage::decode(decoded)?;
        need(page_file.arena == arena, "page-binding")?;
        need(page_file.kind == expected, "page-kind")?;
        Ok(page_file)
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
        let mut seal = [0u8; SEAL];
        read_at_file(
            &seal_path(&self.dir),
            (ordinal - 1) * SEAL as u64,
            &mut seal,
        )
        .map_err(|_| "miss-tape-seal")?;
        m.proof_reads += 1;
        m.proof_read_bytes += SEAL as u64;
        need(tape_seal(ordinal, &record) == seal, "tape-seal")?;
        need(seal == pin, "tape-binding")?;
        let answer = Answer::decode(&record)?;
        Ok(answer.capsule(ordinal))
    }
    pub fn write_file(
        &self,
        kind: FileKind,
        pin: &FilePin,
        raw: &[u8],
        m: &mut Meter,
    ) -> Result<()> {
        safe_name(&pin.name)?;
        need(
            raw.len() as u64 == pin.bytes && sha256(raw) == pin.digest,
            "staged-file",
        )?;
        let path = self.path(pin);
        let mut handle = io(
            OpenOptions::new().write(true).create_new(true).open(&path),
            "occupied-file",
        )?;
        io(handle.write_all(raw), "file write")?;
        io(handle.sync_all(), "file sync")?;
        io(File::open(&self.dir).and_then(|d| d.sync_all()), "dir sync")?;
        let read = fs::read(&path).map_err(|_| "file readback")?;
        need(read == raw, "file readback")?;
        match kind {
            FileKind::Route => {
                m.route_writes += 1;
                m.route_write_bytes += raw.len() as u64;
                m.route_readback_bytes += read.len() as u64;
            }
            FileKind::Rule => {
                m.rule_writes += 1;
                m.rule_write_bytes += raw.len() as u64;
                m.rule_readback_bytes += read.len() as u64;
            }
            FileKind::Page => {
                m.page_writes += 1;
                m.page_write_bytes += raw.len() as u64;
                m.page_readback_bytes += read.len() as u64;
            }
        }
        Ok(())
    }
    pub fn retire_pin(&self, pin: &FilePin, m: &mut Meter) -> Result<()> {
        safe_name(&pin.name)?;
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
            records.is_multiple_of(ANSWER as u64) && seals.is_multiple_of(SEAL as u64),
            "partial tape",
        )?;
        Ok((records / ANSWER as u64, seals / SEAL as u64))
    }
    pub fn write_tape_append(
        &self,
        ordinal: u64,
        record: &[u8; ANSWER],
        seal: &[u8; SEAL],
        m: &mut Meter,
    ) -> Result<()> {
        need(
            ordinal != 0 && ordinal <= u64::MAX / ANSWER as u64,
            "file range",
        )?;
        write_at_sync(&tape_path(&self.dir), (ordinal - 1) * ANSWER as u64, record)?;
        write_at_sync(&seal_path(&self.dir), (ordinal - 1) * SEAL as u64, seal)?;
        let mut read_record = [0u8; ANSWER];
        let mut read_seal = [0u8; SEAL];
        read_at_file(
            &tape_path(&self.dir),
            (ordinal - 1) * ANSWER as u64,
            &mut read_record,
        )?;
        read_at_file(
            &seal_path(&self.dir),
            (ordinal - 1) * SEAL as u64,
            &mut read_seal,
        )?;
        need(
            read_record == *record && read_seal == *seal,
            "tape readback",
        )?;
        m.tape_writes += 1;
        m.tape_write_bytes += (ANSWER + SEAL) as u64;
        m.tape_readback_bytes += (ANSWER + SEAL) as u64;
        Ok(())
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

pub fn route_pins(route: &RouteFile) -> Vec<FilePin> {
    route
        .base
        .iter()
        .map(|b| b.page.pin(route.arena))
        .chain(route.packs.iter().map(|p| p.pin(route.arena)))
        .collect()
}
