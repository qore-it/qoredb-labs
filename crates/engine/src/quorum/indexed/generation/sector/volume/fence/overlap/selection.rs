use super::*;
use mount::custody::Stamp;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
};

pub(super) fn disk<T>(v: std::io::Result<T>) -> Result<T> {
    v.map_err(|_| Failure::Unavailable)
}

pub(super) fn sync(dir: &Path) -> Result<()> {
    disk(File::open(dir).and_then(|f| f.sync_all()))
}

pub(super) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = disk(File::create_new(path))?;
    disk(file.write_all(bytes))?;
    disk(file.set_permissions(fs::Permissions::from_mode(0o400)))?;
    disk(file.sync_all())?;
    #[cfg(test)]
    super::super::tests::close_writer(path, file);
    Ok(())
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Selection {
    header: [u8; 104],
    turn: u64,
    pub(super) masks: Vec<u8>,
    pub(super) banks: Vec<u8>,
}

impl PinSet<'_> {
    pub fn first(&self, masks: &[u8]) -> Result<Selection> {
        require(
            (1..=LIMIT).contains(&self.generations)
                && !masks.is_empty()
                && self.generations.is_multiple_of(masks.len())
                && self.epoch != 0
                && self.root_sha256.len() == 64
                && masks.iter().all(|m| m.count_ones() <= 2 && m >> 5 == 0),
        )?;
        let mut header = [0; 104];
        header[..8].copy_from_slice(b"QDBSLOT1");
        header[8..24].copy_from_slice(&self.domain.0);
        header[24..32].copy_from_slice(&self.epoch.to_le_bytes());
        header[32..40].copy_from_slice(&(self.generations as u64).to_le_bytes());
        header[40..].copy_from_slice(self.root_sha256.as_bytes());
        Ok(Selection {
            header,
            turn: 0,
            masks: masks.to_vec(),
            banks: vec![0; masks.len()],
        })
    }
}

impl Selection {
    pub fn next(&self, i: usize, role: usize) -> Result<Self> {
        self.advance(&[(i, role)])
    }

    pub fn advance(&self, targets: &[(usize, usize)]) -> Result<Self> {
        if !(1..=2).contains(&targets.len()) || (targets.len() == 2 && targets[0].0 == targets[1].0)
        {
            return Err(Failure::Invalid);
        }
        let mut new = self.clone();
        for &(i, role) in targets {
            let m = new.masks.get_mut(i).ok_or(Failure::Invalid)?;
            if role >= 5 || (*m | (1 << role)).count_ones() > 2 {
                return Err(Failure::Invalid);
            }
            *m &= !(1 << role);
            new.banks[i] ^= 1 << role;
        }
        new.turn = new.turn.checked_add(1).ok_or(Failure::Limit)?;
        Ok(new)
    }
    pub fn turn(&self) -> u64 {
        self.turn
    }
    pub fn masks(&self) -> &[u8] {
        &self.masks
    }
    pub fn banks(&self) -> &[u8] {
        &self.banks
    }

    pub fn page(&self) -> [u8; PAGE] {
        let mut page = [0; PAGE];
        page[..104].copy_from_slice(&self.header);
        page[104..112].copy_from_slice(&self.turn.to_le_bytes());
        page[112] = self.masks.len() as u8;
        for (i, (&m, &b)) in self.masks.iter().zip(&self.banks).enumerate() {
            page[113 + 2 * i] = m;
            page[114 + 2 * i] = b;
        }
        page
    }

    pub(super) fn validate(&self, pin: &PinSet<'_>) -> Result<()> {
        require(self.header == pin.first(&self.masks)?.header)
    }
    pub(super) fn role(&self, root: &Path, i: usize, r: usize) -> PathBuf {
        Location::bank(root, i, self.banks[i]).role(r)
    }

    pub(super) fn stage(&self, dir: &Path) -> Result<()> {
        write(&dir.join("NEXT"), &self.page())?;
        sync(dir)
    }

    pub(super) fn check_pending(&self, dir: &Path) -> Result<()> {
        let (_, _, bytes) = checked(&dir.join("NEXT"), PAGE)?;
        require(bytes == self.page())
    }
}

pub(super) struct Marker {
    file: File,
    stamp: Stamp,
    path: PathBuf,
}

impl Marker {
    pub(super) fn open(dir: &Path, s: &Selection) -> Result<Self> {
        let path = dir.join("ACTIVE");
        let (file, stamp, bytes) = checked(&path, PAGE)?;
        require(bytes == s.page() && disk(file.metadata())?.mode() & 0o222 == 0)?;
        Ok(Self { file, stamp, path })
    }
    pub(super) fn check(&self) -> Result<()> {
        self.stamp.matches(&self.file, &self.path)
    }
    pub(super) fn publish(dir: &Path, s: &Selection) -> Result<Self> {
        disk(fs::rename(dir.join("NEXT"), dir.join("ACTIVE")))?;
        sync(dir)?;
        Self::open(dir, s)
    }
}

pub(super) fn inspect(dir: &Path, role: usize) -> Result<Vec<PathBuf>> {
    let m = disk(dir.symlink_metadata())?;
    require(m.is_dir() && m.mode() & 0o022 == 0)?;
    let mut files = vec![];
    for entry in disk(fs::read_dir(dir))? {
        let path = disk(entry)?.path();
        require(["pack", "keys", "root"].iter().any(|suffix| {
            (role < K || *suffix == "pack") && path == dir.join(format!("{role}.{suffix}"))
        }))?;
        regular(&path)?;
        files.push(path);
    }
    Ok(files)
}

fn regular(path: &Path) -> Result<()> {
    let m = disk(path.symlink_metadata())?;
    require(m.is_file() && m.nlink() == 1 && m.mode() & 0o222 == 0)
}

pub(super) fn remove(dir: &Path, role: usize) -> Result<usize> {
    let files = inspect(dir, role)?;
    for p in &files {
        disk(fs::remove_file(p))?;
    }
    sync(dir)?;
    Ok(files.len())
}

pub(super) fn pending(
    dir: &Path,
    selection: &Selection,
    limit: usize,
) -> Result<Vec<(usize, usize)>> {
    let mut debt = Vec::new();
    for (i, &b) in selection.banks.iter().enumerate() {
        for r in 0..5 {
            if selection.masks[i] & (1 << r) != 0 {
                let vacant = Location::bank(&dir.join("slots"), i, b).role(r);
                require(inspect(&vacant, r)?.is_empty())?;
            }
            let path = Location::bank(&dir.join("slots"), i, b ^ 31).role(r);
            if !inspect(&path, r)?.is_empty() {
                require(debt.len() < limit)?;
                debt.push((i, r));
            }
        }
    }
    if disk(dir.join("NEXT").try_exists())? {
        require(!debt.is_empty())?;
    }
    Ok(debt)
}

pub(super) fn discard(dir: &Path, selection: &Selection, i: usize, r: usize) -> Result<usize> {
    let next = dir.join("NEXT");
    if disk(next.try_exists())? {
        regular(&next)?;
        disk(fs::remove_file(next))?;
        sync(dir)?;
    }
    let inactive = Location::bank(&dir.join("slots"), i, selection.banks[i] ^ 31).role(r);
    remove(&inactive, r)
}
