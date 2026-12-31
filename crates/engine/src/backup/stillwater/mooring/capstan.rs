//! Fixed, independently read-back slots; the caller retains the latest tip.
mod fairway;
mod pace;
mod quay;
mod sluice;
mod study;
mod tests;
use super::archive::{Gate, MAX, Overlay, Phases, Tip};
use super::{BAD, LIMIT, digest, ensure};
use crate::{Error, Result};
use std::fs::{File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/capstan-protocol.md"
));
const HEADER: usize = 12;
const SLOTS: u64 = LIMIT + 1;
const BODY: usize = MAX + 4096;
const MARK: usize = 4096;

// Two wall intervals may overlap. Give sync priority over any simultaneous
// readback, and never charge the overlapping time a second time.
fn union(a: Instant, b: Instant, c: Instant, d: Instant) -> Duration {
    (b - a) + (d - c) - b.min(d).saturating_duration_since(a.max(c))
}

struct Bank {
    file: File,
    stride: usize,
}

impl Bank {
    fn open(dir: &Path, stride: usize, new: bool) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(new)
            .create_new(new)
            .open(dir.join("slots"))?;
        let bytes = SLOTS * stride as u64;
        if new {
            file.set_len(bytes)?;
            file.sync_all()?;
            File::open(dir)?.sync_all()?;
        }
        ensure(file.metadata()?.len() == bytes, BAD)?;
        Ok(Self { file, stride })
    }

    fn offset(&self, n: u64) -> u64 {
        (n % SLOTS) * self.stride as u64
    }

    fn read(&self, n: u64) -> Result<Vec<u8>> {
        let mut prefix = [0; HEADER];
        let at = self.offset(n);
        self.file.read_exact_at(&mut prefix, at)?;
        ensure(prefix[..8] == n.to_le_bytes(), BAD)?;
        let len = u32::from_le_bytes(prefix[8..].try_into().unwrap()) as usize;
        ensure(len > 0 && len <= MAX && len <= self.stride - HEADER, BAD)?;
        let mut bytes = vec![0; len];
        self.file.read_exact_at(&mut bytes, at + HEADER as u64)?;
        Ok(bytes)
    }

    fn store(&self, n: u64, data: &[u8]) -> Result<(Instant, Instant, Instant)> {
        ensure(
            data.len() <= MAX && data.len() <= self.stride - HEADER,
            Error::Limit("slot length"),
        )?;
        let mut bytes = Vec::with_capacity(HEADER + data.len());
        bytes.extend(n.to_le_bytes());
        bytes.extend((data.len() as u32).to_le_bytes());
        bytes.extend(data);
        self.file.write_all_at(&bytes, self.offset(n))?;
        let start = Instant::now();
        self.file.sync_all()?;
        let synced = Instant::now();
        ensure(self.read(n)? == data, BAD)?;
        Ok((start, synced, Instant::now()))
    }
}

struct Pair {
    body: Bank,
    marker: Bank,
}

impl Pair {
    fn open(root: &Path, new: bool) -> Result<Self> {
        Ok(Self {
            body: Bank::open(&root.join("queue"), BODY, new)?,
            marker: Bank::open(&root.join("witness"), MARK, new)?,
        })
    }

    fn persist(&self, tip: &Tip, bytes: &[u8], marker: &[u8], phases: &mut Phases) -> Result<()> {
        // A pre-ACK half pair has no authority. Both completions are mandatory.
        let (a, b) = thread::scope(|scope| -> Result<_> {
            let data = scope.spawn(|| self.body.store(tip.n, bytes));
            let index = self.marker.store(tip.n, marker);
            Ok((data.join().unwrap()?, index?))
        })?;
        phases.file = union(a.0, a.1, b.0, b.1);
        phases.check = union(a.0, a.2, b.0, b.2) - phases.file;
        phases.file_calls = 2;
        Ok(())
    }

    fn fetch(&self, expected: &Tip) -> Result<Vec<u8>> {
        let marker = self.marker.read(expected.n)?;
        let selected: Tip = serde_json::from_slice(&marker).map_err(|_| BAD)?;
        ensure(selected == *expected, BAD)?;
        let raw = self.body.read(expected.n)?;
        ensure(digest(&raw) == expected.hash, BAD)?;
        Ok(raw)
    }

    fn recover(root: &Path, base: &str, retained: &Tip) -> Result<(Overlay, u64)> {
        Self::recover_from(root, base, retained, None)
    }

    fn recover_from(
        root: &Path,
        base: &str,
        retained: &Tip,
        origin: Option<&Tip>,
    ) -> Result<(Overlay, u64)> {
        let pair = Self::open(root, false)?;
        ensure(retained.base == base, BAD)?;
        let mut index = Overlay::open(root)?;
        if let Some(anchor) = origin {
            index.check_origin(anchor)?;
        }
        let debt = retained.n.checked_sub(index.cursor.n).ok_or(BAD)?;
        ensure(debt <= LIMIT, BAD)?;
        if debt == 0 && retained.n > 0 {
            Overlay::prior(&pair.fetch(retained)?, retained)?;
        }
        let mut tip = retained.clone();
        let mut chain = vec![];
        while tip.n > index.cursor.n {
            let raw = pair.fetch(&tip)?;
            let prior = Overlay::prior(&raw, &tip)?;
            chain.push(tip);
            tip = prior;
        }
        ensure(tip == index.cursor, BAD)?;
        if tip.n == 0 {
            ensure(tip.hash == base, BAD)?;
        }
        for next in chain.iter().rev() {
            index.apply_image(&pair.fetch(next)?, next, false)?;
        }
        ensure(index.cursor == *retained, BAD)?;
        Ok((index, debt))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Arm {
    Ordinary,
    Files,
    Slots,
}

impl Arm {
    fn init(self, root: &Path, base: &str) -> Result<(Gate, Option<Pair>)> {
        let gate = if self == Self::Files {
            Gate::new(root, base)?
        } else {
            Gate::empty(root, base)?
        };
        let pair = if self == Self::Slots {
            Some(Pair::open(root, true)?)
        } else {
            None
        };
        Ok((gate, pair))
    }
}
