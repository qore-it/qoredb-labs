//! Catamaran's retained pair selects the cut; a source copy never elects itself.
mod tests;

use super::{BAD, CAP, Error, Phases, Result, Window, digest, ensure, exclusive, sync_dir};
use std::fs::{self, File};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

const MAGIC: &[u8; 8] = b"CATBANK1";
const HEADER: usize = 84;
const HASH: usize = 64;
const BANK: u64 = 2_105_344;
const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

struct Frame {
    serial: u64,
    bytes: Vec<u8>,
}

impl Frame {
    fn encode(serial: u64, previous: &str, payload: &[u8]) -> Result<Self> {
        ensure(
            previous.len() == HASH && !payload.is_empty() && payload.len() as u64 <= CAP,
            BAD,
        )?;
        let mut bytes = Vec::with_capacity(HEADER + payload.len() + HASH);
        bytes.extend(MAGIC);
        bytes.extend(serial.to_le_bytes());
        bytes.extend(previous.as_bytes());
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(payload);
        bytes.extend(digest(&bytes).as_bytes());
        ensure(bytes.len() as u64 <= BANK, BAD)?;
        Ok(Self { serial, bytes })
    }

    fn read(file: &File, slot: u64) -> Result<Self> {
        let mut header = [0; HEADER];
        file.read_exact_at(&mut header, slot * BANK)?;
        let serial = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let len = u32::from_le_bytes(header[80..].try_into().unwrap()) as usize;
        ensure(
            &header[..8] == MAGIC && serial % 2 == slot && (1..=CAP).contains(&(len as u64)),
            BAD,
        )?;
        let mut bytes = header.to_vec();
        bytes.resize(HEADER + len + HASH, 0);
        file.read_exact_at(&mut bytes[HEADER..], slot * BANK + HEADER as u64)?;
        let (body, hash) = bytes.split_at(HEADER + len);
        ensure(digest(body).as_bytes() == hash, BAD)?;
        Ok(Self { serial, bytes })
    }

    fn hash(&self) -> Result<&str> {
        std::str::from_utf8(&self.bytes[self.bytes.len() - HASH..]).map_err(|_| BAD)
    }

    fn payload(&self) -> &[u8] {
        &self.bytes[HEADER..self.bytes.len() - HASH]
    }

    fn previous(&self) -> &[u8] {
        &self.bytes[16..80]
    }
}

fn successor(old: &Frame, new: &Frame) -> Result<()> {
    ensure(
        old.serial.checked_add(1) == Some(new.serial) && old.hash()?.as_bytes() == new.previous(),
        BAD,
    )?;
    let a = Window::decode(old.payload())?;
    let b = Window::decode(new.payload())?;
    let before = &a.selected.tip;
    let after = &b.selected.tip;
    ensure(before.base == after.base, BAD)?;
    if old.serial == 0 {
        return ensure(
            old.previous() == ZERO.as_bytes() && before.n == 0 && old.payload() == new.payload(),
            BAD,
        );
    }
    if before == after {
        ensure(a.selected.seal.is_none() && b.selected.seal.is_some(), BAD)?;
        return ensure(
            a.images.len() == b.images.len()
                && a.images
                    .iter()
                    .zip(&b.images)
                    .all(|(x, y)| x.body == y.body),
            BAD,
        );
    }
    ensure(
        a.selected.seal.is_none() || a.selected.seal == b.selected.seal,
        BAD,
    )?;
    let width = match before.n % 8 {
        0 => 4,
        4 | 7 => 1,
        5 => 2,
        _ => return Err(BAD),
    };
    ensure(before.n.checked_add(width) == Some(after.n), BAD)?;
    let start = b.images.len().checked_sub(width as usize).ok_or(BAD)?;
    let first = &b.images[start];
    ensure(
        super::Overlay::prior(&first.body, &first.tip)? == *before,
        BAD,
    )
}

struct Replica {
    path: PathBuf,
    file: File,
}

impl Replica {
    fn create(dir: &Path, frames: &[Frame; 2]) -> Result<Self> {
        let path = dir.join("banks");
        let file = File::options()
            .create_new(true)
            .mode(0o600)
            .read(true)
            .write(true)
            .open(&path)?;
        file.set_len(2 * BANK)?;
        for frame in frames {
            file.write_all_at(&frame.bytes, frame.serial * BANK)?;
        }
        file.sync_all()?;
        sync_dir(dir)?;
        let replica = Self { path, file };
        ensure(replica.current()?.0.bytes == frames[1].bytes, BAD)?;
        Ok(replica)
    }

    fn check_name(&self) -> Result<()> {
        let pinned = self.file.metadata()?;
        let current = fs::symlink_metadata(&self.path)?;
        ensure(
            current.is_file()
                && current.len() == BANK * 2
                && current.nlink() == 1
                && current.dev() == pinned.dev()
                && current.ino() == pinned.ino(),
            BAD,
        )
    }

    fn current(&self) -> Result<(Frame, u64)> {
        self.check_name()?;
        let left = Frame::read(&self.file, 0)?;
        let right = Frame::read(&self.file, 1)?;
        let (old, new) = if left.serial < right.serial {
            (left, right)
        } else {
            (right, left)
        };
        successor(&old, &new)?;
        let read = (old.bytes.len() + new.bytes.len()) as u64;
        Ok((new, read))
    }

    fn write(&self, frame: &Frame) -> Result<[Instant; 4]> {
        let offset = frame.serial % 2 * BANK;
        let mut actual = vec![0; frame.bytes.len()];
        let start = Instant::now();
        self.file.write_all_at(&frame.bytes, offset)?;
        let flush = Instant::now();
        self.file.sync_data()?;
        let end = Instant::now();
        self.file.read_exact_at(&mut actual, offset)?;
        self.check_name()?;
        ensure(actual == frame.bytes, BAD)?;
        Ok([start, flush, end, Instant::now()])
    }
}

pub(super) fn recover(root: &Path) -> Result<Window> {
    let _lock = exclusive(root)?;
    let path = root.join("banks");
    ensure(fs::symlink_metadata(&path)?.is_file(), BAD)?;
    let file = File::options().read(true).write(true).open(&path)?;
    let replica = Replica { path, file };
    let (chosen, _) = replica.current()?;
    // Visibility after an exit does not mean the interrupted sync finished.
    replica.file.sync_all()?;
    ensure(replica.current()?.0.bytes == chosen.bytes, BAD)?;
    Window::decode(chosen.payload())
}

pub(super) struct Mirrors {
    local: Replica,
    retained: Replica,
    expected: Frame,
    intervals: Vec<[[Instant; 4]; 2]>,
}

impl Mirrors {
    pub(super) fn new(dir: &Path, initial: &[u8]) -> Result<(Self, usize)> {
        let zero = Frame::encode(0, ZERO, initial)?;
        let one = Frame::encode(1, zero.hash()?, initial)?;
        let frames = [zero, one];
        let local = Replica::create(&dir.join("source"), &frames)?;
        let retained = Replica::create(&dir.join("selection"), &frames)?;
        let bytes = 2 * (frames[0].bytes.len() + frames[1].bytes.len());
        let [_, expected] = frames;
        Ok((
            Self {
                local,
                retained,
                expected,
                intervals: vec![],
            },
            bytes,
        ))
    }

    pub(super) fn current(&self) -> Result<(Vec<u8>, u64)> {
        let (a, left) = self.local.current()?;
        let (b, right) = self.retained.current()?;
        ensure(
            a.bytes == self.expected.bytes && b.bytes == a.bytes,
            Error::NeedsRecovery,
        )?;
        Ok((a.payload().to_vec(), left + right))
    }

    fn prepare(&self, payload: &[u8]) -> Result<Frame> {
        let serial = self
            .expected
            .serial
            .checked_add(1)
            .ok_or(Error::Limit("bank serial"))?;
        let frame = Frame::encode(serial, self.expected.hash()?, payload)?;
        successor(&self.expected, &frame)?;
        Ok(frame)
    }

    pub(super) fn publish(&mut self, payload: &[u8], bill: &mut Phases) -> Result<usize> {
        let frame = self.prepare(payload)?;
        tests::interrupt(self, &frame)?;
        let [a, b] = thread::scope(|scope| -> Result<_> {
            let local = thread::Builder::new().spawn_scoped(scope, || self.local.write(&frame))?;
            let b = self.retained.write(&frame);
            let a = local.join().map_err(|_| BAD)?;
            Ok([a?, b?])
        })?;
        let overlap = a[2].min(b[2]).saturating_duration_since(a[1].max(b[1]));
        bill.file = (a[2] - a[1]) + (b[2] - b[1]) - overlap;
        bill.check = a[3].max(b[3]) - a[2].max(b[2]);
        bill.directory = Duration::ZERO;
        bill.file_calls = 2;
        self.intervals.push([a, b]);
        let written = 2 * frame.bytes.len();
        self.expected = frame;
        Ok(written)
    }

    pub(super) fn rounds(&self, origin: Instant) -> Vec<[[u64; 4]; 2]> {
        self.intervals
            .iter()
            .map(|round| round.map(|lane| lane.map(|time| (time - origin).as_nanos() as u64)))
            .collect()
    }
}
