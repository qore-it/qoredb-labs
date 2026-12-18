use super::{
    mount::custody::{Stamp, checked},
    *,
};
use rustix::fs::{self, AtFlags, OFlags, StatxFlags};
use std::{
    fs::{File, OpenOptions},
    os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt},
    path::PathBuf,
};

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub struct Alignment {
    pub memory: u32,
    pub offset: u32,
    pub read: u32,
}

impl Alignment {
    // A private replacement can have a different write alignment on the same filesystem.
    pub(super) fn common_read(self, other: Self) -> Option<Self> {
        let offset = self.offset.max(other.offset);
        (self.memory == other.memory
            && self.read == other.read
            && self.offset.is_power_of_two()
            && other.offset.is_power_of_two()
            && self.read > 0
            && self.read <= self.offset.min(other.offset))
        .then_some(Self { offset, ..self })
    }
}

#[test]
fn a_reflink_and_an_unshared_replacement_can_share_a_read_contract() {
    let shared = Alignment {
        memory: 512,
        read: 512,
        offset: 4096,
    };
    let private = Alignment {
        offset: 512,
        ..shared
    };
    assert_eq!(shared.common_read(private), Some(shared));
    assert_eq!(private.common_read(shared), Some(shared));
    for wrong in [
        Alignment {
            read: 4096,
            ..shared
        },
        Alignment {
            memory: 4096,
            ..shared
        },
        Alignment {
            offset: 0,
            ..private
        },
        Alignment {
            offset: 256,
            ..private
        },
    ] {
        assert_eq!(shared.common_read(wrong), None);
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum Access {
    Sector,
    Page,
}

#[repr(align(4096))]
struct Buffer([u8; PAGE]);

pub(super) struct Holder {
    pub role: usize,
    path: PathBuf,
    stamp: Stamp,
    file: File,
}

impl Holder {
    pub(super) fn open(
        path: PathBuf,
        role: usize,
        len: usize,
        align: &mut Option<Alignment>,
        direct: bool,
    ) -> Result<(Self, Vec<u8>)> {
        let (file, stamp, bytes) = checked(&path, len)?;
        let holder = if direct {
            let fresh = Self::attach(path, role, len, align, true)?;
            require(stamp == fresh.stamp)?;
            fresh
        } else {
            stamp.matches(&file, &path)?;
            Self {
                role,
                path,
                stamp,
                file,
            }
        };
        Ok((holder, bytes))
    }

    pub(super) fn attach(
        path: PathBuf,
        role: usize,
        len: usize,
        align: &mut Option<Alignment>,
        direct: bool,
    ) -> Result<Self> {
        let mut flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
        if direct {
            flags |= OFlags::DIRECT;
        }
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(flags.bits() as i32)
            .open(&path)
            .map_err(|_| Failure::Unavailable)?;
        let meta = file.metadata().map_err(|_| Failure::Unavailable)?;
        require(meta.len() == len as u64)?;
        let stamp = Stamp::of(Ok(meta))?;
        if direct {
            // STATX_DIO_READ_ALIGN, not yet a named flag here.
            let read_flag = 0x20000;
            let flags = StatxFlags::DIOALIGN | StatxFlags::from_bits_retain(read_flag);
            let s = fs::statx(&file, "", AtFlags::EMPTY_PATH, flags)
                .map_err(|_| Failure::Unavailable)?;
            let a = Alignment {
                memory: s.stx_dio_mem_align,
                offset: s.stx_dio_offset_align,
                read: if s.stx_mask & read_flag != 0 && s.stx_dio_read_offset_align != 0 {
                    s.stx_dio_read_offset_align
                } else {
                    s.stx_dio_offset_align
                },
            };
            if s.stx_mask & StatxFlags::DIOALIGN.bits() == 0
                || a.memory == 0
                || a.read == 0
                || !PAGE.is_multiple_of(a.memory as usize)
                || !N.is_multiple_of(a.read as usize)
            {
                return Err(Failure::Unavailable);
            }
            *align = Some(
                align
                    .unwrap_or(a)
                    .common_read(a)
                    .ok_or(Failure::Unavailable)?,
            );
        }
        stamp.matches(&file, &path)?;
        Ok(Self {
            role,
            path,
            stamp,
            file,
        })
    }

    pub(super) fn identity(&self) -> Result<[u64; 2]> {
        let m = self.file.metadata().map_err(|_| Failure::Unavailable)?;
        Ok([m.dev(), m.ino()])
    }

    pub(super) fn readback(&self, len: usize) -> Result<Vec<u8>> {
        self.observe(len, || Ok(()))
    }

    pub(super) fn observe(
        &self,
        len: usize,
        first: impl FnOnce() -> Result<()>,
    ) -> Result<Vec<u8>> {
        #[repr(align(4096))]
        struct Block([u8; 65536]);
        let mut block = Block([0; 65536]);
        let mut out = Vec::with_capacity(len);
        let mut first = Some(first);
        self.check()?;
        while out.len() < len {
            let n = block.0.len().min(len - out.len());
            let part = &mut block.0[..n];
            require(
                self.file
                    .read_at(part, out.len() as u64)
                    .map_err(|_| Failure::Unavailable)?
                    == n,
            )?;
            out.extend_from_slice(part);
            if let Some(observe) = first.take() {
                observe()?;
            }
        }
        self.check()?;
        Ok(out)
    }

    pub(super) fn check(&self) -> Result<()> {
        self.stamp.matches(&self.file, &self.path)
    }

    pub(super) fn part(&self, offset: usize, dst: &mut [u8]) -> Result<()> {
        let mut buf = Buffer([0; PAGE]);
        let bytes = buf.0.get_mut(..dst.len()).ok_or(Failure::Invalid)?;
        let n = self
            .file
            .read_at(bytes, offset as u64)
            .map_err(|_| Failure::Unavailable)?;
        require(n == dst.len())?;
        dst.copy_from_slice(bytes);
        Ok(())
    }

    pub(super) fn read(&self, offset: usize, access: Access) -> Result<Sector> {
        let mut value = [0; N];
        match access {
            Access::Sector => self.part(offset, &mut value)?,
            Access::Page => {
                let mut page = [0; PAGE];
                self.part(offset / PAGE * PAGE, &mut page)?;
                let start = offset % PAGE;
                value.copy_from_slice(&page[start..start + N]);
            }
        }
        Ok(value)
    }
}

pub struct Reader {
    pub(super) root: Vec<u8>,
    pub(super) packs: Vec<Holder>,
    pub(super) index: Holder,
    pub(super) len: usize,
    pub(super) k: usize,
    pub(super) positions: usize,
    alignment: Option<Alignment>,
}

impl Reader {
    pub fn alignment(&self) -> Option<Alignment> {
        self.alignment
    }
    pub(super) fn check(&self) -> Result<()> {
        self.index.check()?;
        self.packs.iter().try_for_each(Holder::check)
    }

    pub(super) fn digest(&self, role: usize) -> &[u8] {
        let at = INDEX + self.positions / 2 + role * 32;
        &self.root[at..at + 32]
    }
}

impl Choice<'_> {
    /// Require a positively reported, compatible direct read alignment.
    pub fn open(&self, dir: &Path, missing: u8) -> Result<(Reader, Vec<u8>)> {
        self.acquire(dir, missing, true)
    }

    pub(super) fn acquire(
        &self,
        dir: &Path,
        missing: u8,
        direct: bool,
    ) -> Result<(Reader, Vec<u8>)> {
        let k = self.k;
        geometry(k, self.epoch, self.positions)?;
        if missing.count_ones() > 2 || missing >> (k + 2) != 0 {
            return Err(Failure::Unavailable);
        }
        let dir = std::path::absolute(dir).map_err(|_| Failure::Unavailable)?;
        let copy = missing.trailing_ones() as usize;
        let (_, _, root) = checked(
            &dir.join(format!("{copy}.root")),
            INDEX + self.positions / 2 + (k + 3) * 32,
        )?;
        require(
            hash(&root) == self.root_sha256
                && &root[..8] == b"QDBSEC01"
                && root[8..16] == self.epoch.to_le_bytes()
                && root[16..32] == self.domain.0
                && root[32] == k as u8
                && root[33..35] == (self.positions as u16).to_le_bytes(),
        )?;
        let n = u16::from_le_bytes([root[35], root[36]]) as usize;
        let m = u32::from_le_bytes(root[37..41].try_into().expect("header")) as usize;
        require(n <= 4 * self.positions && m <= 2 << 20 && n > 0)?;
        let len = (n * N + m).div_ceil(PAGE * k) * PAGE;
        let keys = root[HEAD..INDEX]
            .iter()
            .map(|b| b.count_ones() as usize)
            .sum::<usize>();
        require(keys > 0)?;
        let mut alignment = None;
        let (index, table) = Holder::open(
            dir.join(format!("{copy}.keys")),
            copy,
            (keys * N).next_multiple_of(PAGE),
            &mut alignment,
            direct,
        )?;
        let mut contents = vec![];
        let mut packs = vec![];
        for role in 0..k + 2 {
            if missing & (1 << role) != 0 {
                continue;
            }
            let (holder, bytes) = Holder::open(
                dir.join(format!("{role}.pack")),
                role,
                len,
                &mut alignment,
                direct,
            )?;
            contents.push((role, bytes));
            packs.push(holder);
        }
        let reader = Reader {
            root,
            packs,
            index,
            k,
            len,
            positions: self.positions,
            alignment,
        };
        for (role, bytes) in &contents {
            require(sum(bytes) == reader.digest(*role))?;
        }
        require(sum(&table) == reader.digest(k + 2))?;
        let mut raw = Vec::with_capacity(k * len);
        for start in (0..len).step_by(PAGE) {
            let parts = contents
                .iter()
                .map(|(r, b)| (*r, &b[start..start + PAGE]))
                .collect::<Vec<_>>();
            for lane in 0..k {
                if let Some((_, page)) = parts.iter().find(|p| p.0 == lane) {
                    raw.extend_from_slice(page);
                } else {
                    raw.extend(
                        codec::systematic(k, lane, &parts[..k], PAGE).ok_or(Failure::Corrupt)?,
                    );
                }
            }
        }
        let source = unpack(&reader.root[..HEAD], self.domain, &raw, 0)?;
        let rebuilt = pack(self.domain, k, self.epoch, &source)?;
        require(rebuilt.root == reader.root && rebuilt.routes == table)?;
        reader.check()?;
        Ok((reader, source))
    }
}
