//! Streamed digest and held-source identity for source-check.

use std::fs::{File, Metadata};
use std::io::{BufRead, BufReader, Read, Take};

use sha2::{Digest, Sha256};

/// Counts bytes as the wrapped reader consumes them. Hashing in `consume`
/// covers exactly what `read_bounded` drains, including discarded oversized
/// lines and a final line without a newline.
pub(super) struct HashingReader<R> {
    inner: R,
    hasher: Sha256,
}

impl<R> HashingReader<R> {
    pub(super) fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: Sha256::new(),
        }
    }

    pub(super) fn digest_hex(self) -> String {
        encode_hex(&self.hasher.finalize())
    }
}

pub(super) fn bounded_reader(file: &File, length: u64) -> HashingReader<BufReader<Take<&File>>> {
    HashingReader::new(BufReader::with_capacity(64 * 1024, file.take(length)))
}

impl<R: BufRead> Read for HashingReader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let read = self.inner.read(buffer)?;
        self.hasher.update(&buffer[..read]);
        Ok(read)
    }
}

impl<R: BufRead> BufRead for HashingReader<R> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        self.inner.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        if let Ok(buffer) = self.inner.fill_buf() {
            let end = amount.min(buffer.len());
            self.hasher.update(&buffer[..end]);
        }
        self.inner.consume(amount);
    }
}

pub(super) fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SourceIdentity {
    pub(super) device: u64,
    pub(super) inode: u64,
    pub(super) length: u64,
    pub(super) mtime_seconds: i64,
    pub(super) mtime_nanos: i64,
    pub(super) ctime_seconds: i64,
    pub(super) ctime_nanos: i64,
}

impl SourceIdentity {
    pub(super) fn of(metadata: &Metadata) -> Self {
        use std::os::unix::fs::MetadataExt;
        Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            length: metadata.len(),
            mtime_seconds: metadata.mtime(),
            mtime_nanos: metadata.mtime_nsec(),
            ctime_seconds: metadata.ctime(),
            ctime_nanos: metadata.ctime_nsec(),
        }
    }

    pub(super) fn changed(before: Self, after: Self) -> Vec<&'static str> {
        let mut changed = Vec::new();
        if before.device != after.device {
            changed.push("device");
        }
        if before.inode != after.inode {
            changed.push("inode");
        }
        if before.length != after.length {
            changed.push("length");
        }
        if before.mtime_seconds != after.mtime_seconds || before.mtime_nanos != after.mtime_nanos {
            changed.push("mtime");
        }
        if before.ctime_seconds != after.ctime_seconds || before.ctime_nanos != after.ctime_nanos {
            changed.push("ctime");
        }
        changed
    }
}
