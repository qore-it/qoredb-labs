//! Private, disposable spool: copy one declared chunk, verify its exact size
//! and SHA-256, then parse only the verified copy. The original is opened with
//! `O_NOFOLLOW` and never written or re-read after the copy.

use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};
use std::path::Path;

use rustix::fs::{self as linux_fs, AtFlags, Mode, OFlags};
use sha2::{Digest, Sha256};

use super::Stop;
use super::cursor::CursorDir;
use super::manifest::{Chunk, MAX_CHUNK_BYTES, encode_hex};

/// Leave headroom so a spool failure is reported before the filesystem is full.
const SPOOL_RESERVE_BYTES: u64 = 16 * 1024 * 1024;
const COPY_BUFFER_BYTES: usize = 64 * 1024;

pub struct Spool {
    dir: File,
    name: String,
    file: File,
    pub bytes: u64,
}

impl Spool {
    pub fn verify(
        cursor: &CursorDir,
        source_dir: &File,
        chunk: &Chunk,
        index: usize,
    ) -> Result<Self, Stop> {
        if chunk.bytes > MAX_CHUNK_BYTES {
            return Err(Stop::new(
                "chunk_too_large",
                "declared chunk exceeds the configured chunk cap",
            ));
        }
        let name = format!(
            "{}{:06}-{}",
            super::cursor::SPOOL_PREFIX,
            index,
            chunk.sha256
        );
        let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
        let mut source =
            match linux_fs::openat(source_dir, chunk.file.as_str(), flags, Mode::empty()) {
                Ok(fd) => File::from(fd),
                Err(error) => {
                    return Err(Stop::new(
                        "chunk_unreadable",
                        format!("cannot open chunk {:?}: {error}", chunk.file),
                    ));
                }
            };
        let metadata = source.metadata().map_err(|error| {
            Stop::new(
                "chunk_unreadable",
                format!("cannot read chunk {:?} metadata: {error}", chunk.file),
            )
        })?;
        if !metadata.is_file() {
            return Err(Stop::new(
                "chunk_not_regular",
                format!("chunk {:?} is not a regular file", chunk.file),
            ));
        }
        if metadata.len() > chunk.bytes {
            return Err(Stop::new(
                "chunk_size_mismatch",
                format!(
                    "chunk {:?} is {} bytes but the manifest declares {}",
                    chunk.file,
                    metadata.len(),
                    chunk.bytes
                ),
            ));
        }
        if chunk.bytes > 0 {
            check_capacity(cursor, chunk.bytes)?;
        }

        let dir = cursor
            .dir
            .try_clone()
            .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        let file = cursor.create_spool(&name)?;
        let mut spool = Self {
            dir,
            name,
            file,
            bytes: chunk.bytes,
        };

        let mut hasher = Sha256::new();
        let mut buffer = vec![0u8; COPY_BUFFER_BYTES];
        let mut total = 0u64;
        loop {
            let read = source.read(&mut buffer).map_err(|error| {
                Stop::new(
                    "chunk_unreadable",
                    format!("cannot read chunk {:?}: {error}", chunk.file),
                )
            })?;
            if read == 0 {
                break;
            }
            total = total
                .checked_add(read as u64)
                .ok_or_else(|| Stop::new("chunk_size_mismatch", "chunk byte count overflowed"))?;
            if total > chunk.bytes {
                return Err(Stop::new(
                    "chunk_size_mismatch",
                    format!(
                        "chunk {:?} grew past the declared {} bytes while being copied",
                        chunk.file, chunk.bytes
                    ),
                ));
            }
            hasher.update(&buffer[..read]);
            spool
                .file
                .write_all(&buffer[..read])
                .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        }
        if total != chunk.bytes {
            return Err(Stop::new(
                "chunk_size_mismatch",
                format!(
                    "chunk {:?} ended at {} bytes but the manifest declares {}",
                    chunk.file, total, chunk.bytes
                ),
            ));
        }
        let digest = encode_hex(&hasher.finalize());
        if digest != chunk.sha256 {
            return Err(Stop::new(
                "chunk_digest_mismatch",
                format!("chunk {:?} does not match its declared SHA-256", chunk.file),
            ));
        }
        Ok(spool)
    }

    pub fn reader_at(&self, cursor: &CursorDir, offset: u64) -> Result<BufReader<File>, Stop> {
        if offset > self.bytes {
            return Err(Stop::new(
                "cursor_offset_beyond_chunk",
                "cursor byte offset is beyond the active chunk",
            ));
        }
        let mut file = cursor.open_spool(&self.name)?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| Stop::new("spool_unavailable", error.to_string()))?;
        Ok(BufReader::with_capacity(COPY_BUFFER_BYTES, file))
    }

    /// A resume offset must be the end of a physical line, or the chunk end.
    pub fn check_boundary(&self, cursor: &CursorDir, offset: u64) -> Result<(), Stop> {
        if offset == 0 || offset == self.bytes {
            return Ok(());
        }
        if offset > self.bytes {
            return Err(Stop::new(
                "cursor_offset_beyond_chunk",
                "cursor byte offset is beyond the active chunk",
            ));
        }
        let byte = cursor.read_byte_at(&self.file, offset - 1)?;
        if byte != b'\n' {
            return Err(Stop::new(
                "cursor_offset_not_line_boundary",
                "cursor byte offset does not follow a newline",
            ));
        }
        Ok(())
    }
}

impl Drop for Spool {
    fn drop(&mut self) {
        let _ = linux_fs::unlinkat(&self.dir, self.name.as_str(), AtFlags::empty());
    }
}

fn check_capacity(cursor: &CursorDir, bytes: u64) -> Result<(), Stop> {
    let Some(free) = available_bytes(&cursor.path) else {
        return Ok(());
    };
    let needed = bytes.saturating_add(SPOOL_RESERVE_BYTES);
    if free < needed {
        return Err(Stop::new(
            "spool_capacity",
            format!(
                "cursor filesystem has {free} bytes available; the chunk needs {needed} including reserve"
            ),
        ));
    }
    Ok(())
}

fn available_bytes(path: &Path) -> Option<u64> {
    linux_fs::statvfs(path)
        .ok()
        .map(|stats| stats.f_bavail.saturating_mul(stats.f_frsize))
}
