//! Strict `qoredb.import/v1` manifest parsing and a held source directory.
//!
//! The manifest is read once, bounded, into memory; its raw SHA-256 and length
//! become the parser/namespace identity stored in the cursor. Chunks are simple
//! basenames in the manifest's parent directory, opened later with
//! `O_NOFOLLOW` relative to that held directory.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use rustix::fs::{self as linux_fs, Mode, OFlags};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use super::Stop;

pub const SCHEMA: &str = "qoredb.import/v1";
/// Bounded manifest memory. 131072 chunks with generous formatting fit.
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_CHUNKS: usize = 131_072;
/// 128 MiB per chunk; 131072 chunks can declare 16 TiB raw bytes.
pub const MAX_CHUNK_BYTES: u64 = 128 * 1024 * 1024;
/// 16 TiB binary: the product of the per-chunk and chunk-count bounds.
pub const MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024 * 1024 * 1024;
pub const MAX_NAMESPACE_BYTES: usize = 64;
pub const MAX_FILE_BYTES: usize = 200;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireManifest {
    schema: String,
    namespace: String,
    chunks: Vec<WireChunk>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireChunk {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Clone)]
pub struct Chunk {
    pub file: String,
    pub bytes: u64,
    pub sha256: String,
}

pub struct Manifest {
    pub raw_sha256: String,
    pub raw_bytes: u64,
    pub namespace: String,
    pub chunks: Vec<Chunk>,
    pub source_dir: File,
    pub source_dir_path: String,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Identity {
    device: u64,
    inode: u64,
    length: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

fn identity(metadata: &std::fs::Metadata) -> Identity {
    Identity {
        device: metadata.dev(),
        inode: metadata.ino(),
        length: metadata.len(),
        mtime: (metadata.mtime(), metadata.mtime_nsec()),
        ctime: (metadata.ctime(), metadata.ctime_nsec()),
    }
}

pub fn read(path: &str) -> Result<Manifest, Stop> {
    let source = Path::new(path);
    let initial = std::fs::symlink_metadata(source).map_err(|error| {
        Stop::new(
            "manifest_unreadable",
            format!("cannot stat manifest: {error}"),
        )
    })?;
    if initial.file_type().is_symlink() {
        return Err(Stop::new(
            "manifest_symlink",
            "manifest is a symbolic link; pass the real regular file",
        ));
    }
    if !initial.is_file() {
        return Err(Stop::new(
            "manifest_not_regular",
            "manifest is not a regular file",
        ));
    }
    if initial.len() > MAX_MANIFEST_BYTES {
        return Err(Stop::new(
            "manifest_too_large",
            format!(
                "manifest length {} exceeds the {} byte limit",
                initial.len(),
                MAX_MANIFEST_BYTES
            ),
        ));
    }

    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = match linux_fs::open(source, flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(error) => {
            return Err(Stop::new(
                "manifest_unreadable",
                format!("cannot open manifest: {error}"),
            ));
        }
    };
    let opened = file
        .metadata()
        .map_err(|error| Stop::new("manifest_unreadable", format!("manifest metadata: {error}")))?;
    if !opened.is_file() {
        return Err(Stop::new(
            "manifest_not_regular",
            "opened manifest is not a regular file",
        ));
    }
    if opened.len() > MAX_MANIFEST_BYTES {
        return Err(Stop::new(
            "manifest_too_large",
            format!(
                "manifest length {} exceeds the {} byte limit",
                opened.len(),
                MAX_MANIFEST_BYTES
            ),
        ));
    }
    let initial_identity = identity(&initial);
    let opened_identity = identity(&opened);
    if initial_identity != opened_identity {
        return Err(Stop::new(
            "manifest_replaced",
            "manifest changed between naming and opening",
        ));
    }

    let mut raw = Vec::new();
    (&file)
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut raw)
        .map_err(|error| {
            Stop::new(
                "manifest_unreadable",
                format!("cannot read manifest: {error}"),
            )
        })?;
    if raw.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Stop::new(
            "manifest_too_large",
            format!("manifest grew past the {MAX_MANIFEST_BYTES} byte limit"),
        ));
    }
    drop(file);

    let after = std::fs::symlink_metadata(source)
        .map_err(|error| Stop::new("manifest_unreadable", format!("manifest metadata: {error}")))?;
    if after.file_type().is_symlink()
        || !after.is_file()
        || identity(&after) != opened_identity
        || identity(&after) != initial_identity
    {
        return Err(Stop::new(
            "manifest_changed",
            "manifest changed while it was being read",
        ));
    }

    let canonical = std::fs::canonicalize(source)
        .map_err(|error| Stop::new("manifest_unreadable", format!("manifest path: {error}")))?;
    let parent = canonical.parent().ok_or_else(|| {
        Stop::new(
            "manifest_unreadable",
            "manifest has no parent directory to use as the source root",
        )
    })?;
    let dir_flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let dir = match linux_fs::open(parent, dir_flags, Mode::empty()) {
        Ok(fd) => File::from(fd),
        Err(error) => {
            return Err(Stop::new(
                "source_dir_unreadable",
                format!("cannot open the manifest's parent directory: {error}"),
            ));
        }
    };
    if !dir
        .metadata()
        .map_err(|error| Stop::new("source_dir_unreadable", error.to_string()))?
        .is_dir()
    {
        return Err(Stop::new(
            "source_dir_unreadable",
            "manifest parent is not a directory",
        ));
    }

    let parsed = parse(&raw)?;
    let mut digest = Sha256::new();
    digest.update(&raw);
    Ok(Manifest {
        raw_sha256: encode_hex(&digest.finalize()),
        raw_bytes: raw.len() as u64,
        namespace: parsed.0,
        chunks: parsed.1,
        source_dir: dir,
        source_dir_path: parent.to_string_lossy().into_owned(),
    })
}

fn parse(raw: &[u8]) -> Result<(String, Vec<Chunk>), Stop> {
    let wire: WireManifest = serde_json::from_slice(raw).map_err(|error| {
        Stop::new(
            "manifest_schema",
            format!("manifest is not valid qoredb.import/v1 JSON: {error}"),
        )
    })?;
    if wire.schema != SCHEMA {
        return Err(Stop::new(
            "manifest_schema",
            format!("manifest schema must be {SCHEMA:?}, not {:?}", wire.schema),
        ));
    }
    validate_namespace(&wire.namespace)?;
    if wire.chunks.len() > MAX_CHUNKS {
        return Err(Stop::new(
            "manifest_cap",
            format!(
                "manifest declares {} chunks, above the {MAX_CHUNKS} chunk limit",
                wire.chunks.len()
            ),
        ));
    }
    let mut seen = BTreeSet::new();
    let mut total = 0u64;
    let mut chunks = Vec::with_capacity(wire.chunks.len());
    for chunk in wire.chunks {
        validate_file(&chunk.file)?;
        if !seen.insert(chunk.file.clone()) {
            return Err(Stop::new(
                "manifest_duplicate_file",
                format!("chunk file {:?} is declared more than once", chunk.file),
            ));
        }
        if chunk.bytes > MAX_CHUNK_BYTES {
            return Err(Stop::new(
                "chunk_too_large",
                format!(
                    "chunk {:?} declares {} bytes, above the {MAX_CHUNK_BYTES} byte limit",
                    chunk.file, chunk.bytes
                ),
            ));
        }
        total = total
            .checked_add(chunk.bytes)
            .ok_or_else(|| Stop::new("manifest_cap", "declared chunk bytes overflow u64"))?;
        if total > MAX_TOTAL_BYTES {
            return Err(Stop::new(
                "manifest_cap",
                format!("declared chunk bytes exceed the {MAX_TOTAL_BYTES} byte limit"),
            ));
        }
        if chunk.sha256.len() != 64
            || !chunk
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        {
            return Err(Stop::new(
                "chunk_digest_invalid",
                format!(
                    "chunk {:?} sha256 must be 64 lowercase hex characters",
                    chunk.file
                ),
            ));
        }
        chunks.push(Chunk {
            file: chunk.file,
            bytes: chunk.bytes,
            sha256: chunk.sha256,
        });
    }
    Ok((wire.namespace, chunks))
}

fn validate_namespace(namespace: &str) -> Result<(), Stop> {
    if namespace.is_empty() || namespace.len() > MAX_NAMESPACE_BYTES {
        return Err(Stop::new(
            "manifest_schema",
            format!("namespace must be 1..={MAX_NAMESPACE_BYTES} bytes"),
        ));
    }
    if !namespace
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
    {
        return Err(Stop::new(
            "manifest_schema",
            "namespace may contain only ASCII letters, digits, '-' and '_'",
        ));
    }
    Ok(())
}

fn validate_file(file: &str) -> Result<(), Stop> {
    if file.is_empty() || file.len() > MAX_FILE_BYTES {
        return Err(Stop::new(
            "manifest_schema",
            format!("chunk file must be 1..={MAX_FILE_BYTES} bytes"),
        ));
    }
    if file == "." || file == ".." || file.contains('/') {
        return Err(Stop::new(
            "manifest_schema",
            format!("chunk file {file:?} must be a plain basename"),
        ));
    }
    if !file
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(Stop::new(
            "manifest_schema",
            format!("chunk file {file:?} contains unsupported characters"),
        ));
    }
    if !file.ends_with(".ndjson") {
        return Err(Stop::new(
            "manifest_schema",
            format!("chunk file {file:?} must end with .ndjson"),
        ));
    }
    Ok(())
}

pub fn encode_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_fixed_schema_and_rejects_escapes() {
        let raw = br#"{"schema":"qoredb.import/v1","namespace":"ns-1","chunks":[{"file":"a.ndjson","bytes":3,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#;
        let (namespace, chunks) = parse(raw).unwrap();
        assert_eq!(namespace, "ns-1");
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].bytes, 3);

        for bad in [
            br#"{"schema":"v2","namespace":"n","chunks":[]}"#.as_slice(),
            br#"{"schema":"qoredb.import/v1","namespace":"n/x","chunks":[]}"#.as_slice(),
            br#"{"schema":"qoredb.import/v1","namespace":"n","chunks":[{"file":"../a.ndjson","bytes":1,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#.as_slice(),
            br#"{"schema":"qoredb.import/v1","namespace":"n","chunks":[{"file":"a.ndjson","bytes":1,"sha256":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}]}"#.as_slice(),
            br#"{"schema":"qoredb.import/v1","namespace":"n","chunks":[{"file":"a.ndjson","bytes":1,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"},{"file":"a.ndjson","bytes":1,"sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}]}"#.as_slice(),
            br#"{"schema":"qoredb.import/v1","namespace":"n","chunks":[],"extra":1}"#.as_slice(),
        ] {
            assert!(parse(bad).is_err(), "should reject: {}", String::from_utf8_lossy(bad));
        }
    }
}
