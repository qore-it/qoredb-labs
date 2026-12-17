//! Offline loss probe, not an election. Always charge the unresolved suffix.
use super::{
    reader::{check_file, read},
    *,
};
use std::{
    fs::File,
    os::unix::fs::{FileExt, MetadataExt},
};

#[derive(Debug, Eq, PartialEq)]
pub struct Coverage {
    pub positions: u64,
    pub transferred: u64,
    pub restored: bool,
}

impl Reader {
    fn inspect(&self, target: &File) -> Result<Vec<(bool, bool)>> {
        check_file(target, &self.anchor)?;
        self.sections
            .iter()
            .map(|s| {
                let page = read(target, s.offset, PAGE)?;
                let body = read(target, s.offset + PAGE as u64, s.index.body_bytes)?;
                Ok((
                    hash(&page) != s.page_sha256,
                    hash(&body) != s.index.body_sha256,
                ))
            })
            .collect()
    }

    /// Rehash each page and every padded body, including abort and read-only inputs.
    pub fn verify(&self) -> Result<()> {
        require(self.inspect(&self.file)?.iter().all(|&(a, b)| !a && !b))
    }

    /// Replace missing parts in an exclusively owned, disposable image of this same cut.
    /// `pending` is the number of newest positions still requiring adoption.
    pub fn repair_copy(&self, copy: &File, pending: u8) -> Result<Coverage> {
        let pending = u64::from(pending);
        let end = self.tip().slot;
        if pending > MAX_TAIL || pending > end {
            return Err(Failure::Limit);
        }
        let id = |f: &File| {
            f.metadata()
                .map(|m| (m.dev(), m.ino()))
                .map_err(|_| Failure::Unavailable)
        };
        if id(&self.file)? == id(copy)? {
            return Err(Failure::Invalid);
        }
        self.verify()?;
        let missing = self.inspect(copy)?;
        let mut positions = pending;
        for (s, &(page, body)) in self.sections.iter().zip(&missing) {
            if page || body {
                positions += s
                    .index
                    .tip
                    .slot
                    .min(end - pending)
                    .saturating_sub(s.index.parent.slot);
            }
        }
        if positions > MAX_TAIL {
            return Ok(Coverage {
                positions,
                transferred: 0,
                restored: false,
            });
        }
        let mut transferred = 0;
        for (s, (page, body)) in self.sections.iter().zip(missing) {
            for (needed, offset, len, stamp) in [
                (
                    body,
                    s.offset + PAGE as u64,
                    s.index.body_bytes,
                    &s.index.body_sha256,
                ),
                (page, s.offset, PAGE, &s.page_sha256),
            ] {
                if needed {
                    let bytes = read(&self.file, offset, len)?;
                    require(hash(&bytes) == *stamp)?;
                    copy.write_all_at(&bytes, offset)
                        .map_err(|_| Failure::Unknown)?;
                    transferred += len as u64;
                }
            }
        }
        if transferred != 0 {
            copy.sync_data().map_err(|_| Failure::Unknown)?;
        }
        let reopened = Reader::open(
            copy.try_clone().map_err(|_| Failure::Unavailable)?,
            &self.anchor,
        )?;
        reopened.verify()?;
        Ok(Coverage {
            positions,
            transferred,
            restored: true,
        })
    }
}
