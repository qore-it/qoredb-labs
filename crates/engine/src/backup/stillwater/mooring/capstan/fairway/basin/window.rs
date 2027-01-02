//! One separately retained, self-contained selection. No scan for a newer tip.
mod banks;
use super::{BAD, Image, LIMIT, MAX, Overlay, Phases, Seal, Selection, Tip, digest, ensure};
use crate::{
    Error, Result,
    backup::{read_bounded, sync_dir},
};
use rustix::fs::{FlockOperation, flock};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

const MAGIC: &[u8] = b"Basin01\n";
const CAP: u64 = LIMIT * MAX as u64 + 4096;
const CHECK: usize = 64;

pub(in super::super) struct Window {
    pub selected: Selection,
    pub images: Vec<Image>,
}

fn field<'a>(rest: &mut &'a [u8], limit: usize) -> Result<&'a [u8]> {
    let (len, body) = rest.split_first_chunk::<4>().ok_or(BAD)?;
    let n = u32::from_le_bytes(*len) as usize;
    ensure(n > 0 && n <= limit, BAD)?;
    let (value, later) = body.split_at_checked(n).ok_or(BAD)?;
    *rest = later;
    Ok(value)
}

impl Window {
    pub fn recover(dir: &Path, twin: bool) -> Result<Self> {
        if twin {
            banks::recover(&dir.join("selection"))
        } else {
            Self::read(dir)
        }
    }

    pub fn local(source: &Path) -> Result<Self> {
        banks::recover(source)
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let header = serde_json::to_vec(&self.selected).map_err(|_| BAD)?;
        ensure(
            header.len() <= 1024 && self.images.len() <= LIMIT as usize,
            BAD,
        )?;
        let mut bytes = MAGIC.to_vec();
        for value in std::iter::once(&header).chain(self.images.iter().map(|i| &i.body)) {
            ensure(!value.is_empty() && value.len() <= MAX, BAD)?;
            bytes.extend((value.len() as u32).to_le_bytes());
            bytes.extend(value);
        }
        let hash = digest(&bytes);
        bytes.extend(hash.as_bytes());
        ensure(bytes.len() as u64 <= CAP, BAD)?;
        Ok(bytes)
    }

    fn decode(raw: &[u8]) -> Result<Self> {
        ensure(raw.len() as u64 <= CAP, BAD)?;
        let (data, check) = raw
            .split_at_checked(raw.len().checked_sub(CHECK).ok_or(BAD)?)
            .ok_or(BAD)?;
        ensure(digest(data).as_bytes() == check, BAD)?;
        let mut rest = data.strip_prefix(MAGIC).ok_or(BAD)?;
        let header = field(&mut rest, 1024)?;
        let selected: Selection = serde_json::from_slice(header).map_err(|_| BAD)?;
        ensure(
            serde_json::to_vec(&selected).map_err(|_| BAD)? == header,
            BAD,
        )?;
        if let Some(seal) = &selected.seal {
            ensure(
                seal.anchor.n > 0
                    && seal.anchor.n < selected.tip.n
                    && seal.anchor.base == selected.tip.base
                    && seal.bytes > 0,
                BAD,
            )?;
        }
        let mut bodies = Vec::new();
        while !rest.is_empty() {
            ensure(bodies.len() < LIMIT as usize, BAD)?;
            bodies.push(field(&mut rest, MAX)?);
        }
        ensure(bodies.is_empty() == (selected.tip.n == 0), BAD)?;
        let mut tip = selected.tip.clone();
        let mut images = Vec::with_capacity(bodies.len());
        for body in bodies.into_iter().rev() {
            let prior = Overlay::prior(body, &tip)?;
            images.push(Image {
                tip,
                body: body.to_vec(),
            });
            tip = prior;
        }
        ensure(tip.n != 0 || tip.hash == tip.base, BAD)?;
        images.reverse();
        Ok(Self { selected, images })
    }

    pub fn read(dir: &Path) -> Result<Self> {
        Self::decode(&read_bounded(&dir.join("selection/latest"), CAP)?)
    }

    pub fn apply(&self, index: &mut Overlay) -> Result<u64> {
        let debt = self.selected.tip.n.checked_sub(index.cursor.n).ok_or(BAD)?;
        ensure(debt <= LIMIT && debt <= self.images.len() as u64, BAD)?;
        let pending = &self.images[self.images.len() - debt as usize..];
        let mut prior = &index.cursor;
        for img in pending {
            ensure(Overlay::prior(&img.body, &img.tip)? == *prior, BAD)?;
            prior = &img.tip;
        }
        ensure(*prior == self.selected.tip, BAD)?;
        for img in pending {
            index.apply_image(&img.body, &img.tip, false)?;
        }
        ensure(index.cursor == self.selected.tip, BAD)?;
        Ok(debt)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in super::super) enum Boundary {
    Written,
    Synced,
    Renamed,
    Durable,
    Checked,
}

fn replace(
    path: &Path,
    parent: &File,
    bytes: &[u8],
    bill: &mut Phases,
    mut hook: impl FnMut(Boundary),
) -> Result<()> {
    let temp = path.join("pending");
    let latest = path.join("latest");
    let mut out = File::create_new(&temp)?;
    out.write_all(bytes)?;
    hook(Boundary::Written);
    let start = Instant::now();
    out.sync_all()?;
    bill.file += start.elapsed();
    bill.file_calls += 1;
    hook(Boundary::Synced);
    fs::rename(temp, &latest)?;
    hook(Boundary::Renamed);
    let start = Instant::now();
    parent.sync_all()?;
    bill.directory += start.elapsed();
    bill.dir_calls += 1;
    hook(Boundary::Durable);
    let start = Instant::now();
    ensure(read_bounded(&latest, CAP)? == bytes, BAD)?;
    bill.check += start.elapsed();
    hook(Boundary::Checked);
    Ok(())
}

pub(in super::super) struct Publisher {
    path: PathBuf,
    lock: File,
    expected: String,
    blocked: bool,
    cohorts: bool,
    mirrors: Option<banks::Mirrors>,
    pub initial_bytes: usize,
    pub carried: u64,
    pub prior_bytes: u64,
    pub peak: usize,
}

fn exclusive(path: &Path) -> Result<File> {
    let file = File::open(path)?;
    flock(&file, FlockOperation::NonBlockingLockExclusive).map_err(|_| Error::NeedsRecovery)?;
    Ok(file)
}

impl Publisher {
    pub fn rounds(&self, origin: Instant) -> Vec<[[u64; 4]; 2]> {
        self.mirrors
            .as_ref()
            .map_or_else(Vec::new, |m| m.rounds(origin))
    }

    pub fn twin(dir: &Path, first: Tip) -> Result<Self> {
        Self::provision(dir, first, true)
    }

    pub fn create_cohort(dir: &Path, first: Tip) -> Result<Self> {
        let mut writer = Self::create(dir, first)?;
        writer.cohorts = true;
        Ok(writer)
    }

    pub fn create(dir: &Path, first: Tip) -> Result<Self> {
        Self::provision(dir, first, false)
    }

    fn provision(dir: &Path, first: Tip, twin: bool) -> Result<Self> {
        ensure(first.n == 0 && first.base == first.hash, BAD)?;
        let path = dir.join("selection");
        fs::create_dir(&path)?;
        sync_dir(dir)?;
        let lock = exclusive(&path)?;
        let initial = Window {
            selected: Selection {
                tip: first,
                seal: None,
            },
            images: vec![],
        };
        let bytes = initial.encode()?;
        let (mirrors, initial_bytes) = if twin {
            let (pair, written) = banks::Mirrors::new(dir, &bytes)?;
            (Some(pair), written)
        } else {
            replace(&path, &lock, &bytes, &mut Phases::default(), |_| {})?;
            (None, bytes.len())
        };
        Ok(Self {
            path,
            lock,
            expected: digest(&bytes),
            blocked: false,
            cohorts: twin,
            mirrors,
            initial_bytes,
            carried: 0,
            prior_bytes: 0,
            peak: 0,
        })
    }

    pub(in super::super) fn publish(
        &mut self,
        folded: u64,
        group: &[Image],
        seal: Option<Seal>,
        bill: &mut Phases,
        hook: impl FnMut(Boundary),
    ) -> Result<usize> {
        ensure(!self.blocked, Error::NeedsRecovery)?;
        self.blocked = true;
        let (raw, cost) = if let Some(mirrors) = self.mirrors.as_ref() {
            mirrors.current()?
        } else {
            let bytes = read_bounded(&self.path.join("latest"), CAP)?;
            let len = bytes.len() as u64;
            (bytes, len)
        };
        self.prior_bytes += cost;
        ensure(digest(&raw) == self.expected, Error::NeedsRecovery)?;
        let mut next = Window::decode(&raw)?;
        let prior = &next.selected;
        ensure(prior.seal.is_none() || prior.seal == seal, BAD)?;
        if group.is_empty() {
            // Only a generation switch may repeat an ordinal.
            ensure(prior.seal.is_none() && seal.is_some(), BAD)?;
        } else {
            if self.cohorts {
                let width = match prior.tip.n % 8 {
                    0 => 4,
                    4 | 7 => 1,
                    5 => 2,
                    _ => return Err(BAD),
                };
                ensure(group.len() == width, BAD)?;
            } else {
                ensure(group.len() <= 2, BAD)?;
            }
            let debt = prior.tip.n.checked_sub(folded).ok_or(BAD)?;
            ensure(
                debt + group.len() as u64 <= LIMIT,
                Error::Limit("Basin window"),
            )?;
            next.images.retain(|i| i.tip.n > folded);
            ensure(next.images.len() as u64 == debt, BAD)?;
        }
        self.carried += next.images.iter().map(|i| i.body.len() as u64).sum::<u64>();
        for img in group {
            ensure(
                Overlay::prior(&img.body, &img.tip)? == next.selected.tip,
                BAD,
            )?;
            next.selected.tip = img.tip.clone();
            next.images.push(img.clone());
        }
        next.selected.seal = seal;
        let bytes = next.encode()?;
        Window::decode(&bytes)?;
        self.peak = self.peak.max(next.images.len());
        let written = if let Some(mirrors) = self.mirrors.as_mut() {
            mirrors.publish(&bytes, bill)?
        } else {
            replace(&self.path, &self.lock, &bytes, bill, hook)?;
            bytes.len()
        };
        self.expected = digest(&bytes);
        self.blocked = false;
        Ok(written)
    }
}

#[test]
fn missing_or_replaced_selection_blocks_the_owner() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let tip = Tip {
        base: digest(b"initial"),
        n: 0,
        hash: digest(b"initial"),
    };
    let mut writer = Publisher::create(dir, tip.clone())?;
    assert!(exclusive(&dir.join("selection")).is_err());
    let name = dir.join("selection/latest");
    fs::remove_file(&name)?;
    assert!(Window::read(dir).is_err());
    let different = Tip {
        base: digest(b"other"),
        n: 0,
        hash: digest(b"other"),
    };
    let foreign = Window {
        selected: Selection {
            tip: different,
            seal: None,
        },
        images: vec![],
    }
    .encode()?;
    fs::write(&name, &foreign)?;
    assert!(matches!(
        writer.publish(0, &[], None, &mut Phases::default(), |_| {}),
        Err(Error::NeedsRecovery)
    ));
    assert_eq!(fs::read(name)?, foreign);
    Ok(())
}
