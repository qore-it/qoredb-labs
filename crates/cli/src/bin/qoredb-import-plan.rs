#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs::{File, Metadata};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::process::ExitCode;

use rustix::fs::{Mode, OFlags, open, openat};
use serde::Serialize;
use sha2::{Digest, Sha256};

const MAX_CHUNKS: usize = 131_072;
const MAX_ORDER_BYTES: u64 = 32 * 1024 * 1024;
const MAX_CHUNK_BYTES: u64 = 128 * 1024 * 1024;
const USAGE: &str = "\
usage: qoredb-import-plan SOURCE_DIR ORDER_FILE NAMESPACE --max-bytes N

Hash the explicitly ordered NDJSON chunks in SOURCE_DIR and print a manifest.
ORDER_FILE is UTF-8 with one chunk basename per line. Put the manifest in
SOURCE_DIR. This does not rewrite, parse, or import any source records.
One manifest covers at most 131072 chunks x 128 MiB = 16 TiB of raw source
bytes; a multi-PB import needs several sequential manifests and cursors.
";

type PlanResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Serialize)]
struct Manifest {
    schema: &'static str,
    namespace: String,
    chunks: Vec<Chunk>,
}

#[derive(Serialize)]
struct Chunk {
    file: String,
    bytes: u64,
    sha256: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl Stamp {
    fn file(metadata: Metadata) -> PlanResult<Self> {
        if !metadata.is_file() {
            return Err("input is not a regular file".into());
        }
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            len: metadata.len(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    if args == ["--help"] || args == ["-h"] {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let [root, list, namespace, flag, cap] = args.as_slice() else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    let Some((namespace, cap)) = namespace
        .to_str()
        .zip(cap.to_str().and_then(|s| s.parse::<u64>().ok()))
    else {
        eprint!("{USAGE}");
        return ExitCode::from(2);
    };
    if flag != OsStr::new("--max-bytes") || cap == 0 || !valid_namespace(namespace) {
        eprintln!("invalid namespace or nonpositive --max-bytes");
        return ExitCode::from(2);
    }
    match build(Path::new(root), Path::new(list), namespace, cap).and_then(emit) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("import plan: {error}");
            ExitCode::FAILURE
        }
    }
}

fn emit(manifest: Manifest) -> PlanResult<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &manifest)?;
    writeln!(out)?;
    Ok(())
}

fn read_flags() -> OFlags {
    OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK
}

fn token_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')
}

fn valid_namespace(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(token_byte)
}

fn valid_basename(text: &str) -> bool {
    (1..=128).contains(&text.len())
        && text.as_bytes()[0].is_ascii_alphanumeric()
        && text.ends_with(".ndjson")
        && text.bytes().all(|byte| token_byte(byte) || byte == b'.')
}

fn order_file(path: &Path) -> PlanResult<Vec<String>> {
    let file = File::from(open(path, read_flags(), Mode::empty())?);
    let before = Stamp::file(file.metadata()?)?;
    if before.len > MAX_ORDER_BYTES {
        return Err("order file exceeds its byte cap".into());
    }
    let mut input = String::new();
    (&file).take(before.len).read_to_string(&mut input)?;
    if input.len() as u64 != before.len || Stamp::file(file.metadata()?)? != before {
        return Err("order file changed while held".into());
    }
    let mut names = BTreeSet::new();
    let mut ordered = Vec::new();
    for name in input.lines() {
        if ordered.len() == MAX_CHUNKS {
            return Err("order file lists too many chunks".into());
        }
        if !valid_basename(name) {
            return Err(format!("invalid chunk basename on line {}", ordered.len() + 1).into());
        }
        if !names.insert(name) {
            return Err(format!("duplicate chunk basename on line {}", ordered.len() + 1).into());
        }
        ordered.push(name.to_owned());
    }
    if ordered.is_empty() {
        return Err("order file lists no chunks".into());
    }
    Ok(ordered)
}

fn open_chunk(root: &File, name: &str) -> PlanResult<File> {
    Ok(File::from(openat(root, name, read_flags(), Mode::empty())?))
}

fn build(root: &Path, list: &Path, namespace: &str, cap: u64) -> PlanResult<Manifest> {
    let root = File::from(open(root, read_flags() | OFlags::DIRECTORY, Mode::empty())?);
    let ordered = order_file(list)?;
    let mut admitted = Vec::with_capacity(ordered.len());
    let mut total = 0u64;
    for file in ordered {
        let stamp = Stamp::file(open_chunk(&root, &file)?.metadata()?)?;
        if !(1..=MAX_CHUNK_BYTES).contains(&stamp.len) {
            return Err(format!("chunk {file} must contain 1..={MAX_CHUNK_BYTES} bytes").into());
        }
        total = total
            .checked_add(stamp.len)
            .ok_or("source byte count overflow")?;
        if total > cap {
            return Err("chunks exceed --max-bytes; no chunk content was read".into());
        }
        admitted.push((file, stamp));
    }
    let mut buffer = vec![0u8; 64 * 1024];
    let chunks = admitted
        .into_iter()
        .map(|(file, stamp)| fingerprint(&root, file, stamp, &mut buffer))
        .collect::<PlanResult<Vec<_>>>()?;
    Ok(Manifest {
        schema: "qoredb.import/v1",
        namespace: namespace.to_owned(),
        chunks,
    })
}

fn fingerprint(root: &File, name: String, before: Stamp, buffer: &mut [u8]) -> PlanResult<Chunk> {
    let file = open_chunk(root, &name)?;
    if Stamp::file(file.metadata()?)? != before {
        return Err(format!("chunk {name} changed before hashing").into());
    }
    let mut reader = (&file).take(before.len);
    let mut hasher = Sha256::new();
    loop {
        let count = reader.read(buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    if reader.limit() != 0
        || Stamp::file(file.metadata()?)? != before
        || Stamp::file(open_chunk(root, &name)?.metadata()?)? != before
    {
        return Err(format!("chunk {name} changed while hashing").into());
    }
    Ok(Chunk {
        file: name,
        bytes: before.len,
        sha256: hex(&hasher.finalize()),
    })
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn keeps_explicit_order_and_exact_hashes() {
        let scratch = tempfile::tempdir().unwrap();
        let order = scratch.path().join("order");
        fs::write(&order, "b.ndjson\r\na.ndjson\n").unwrap();
        fs::write(scratch.path().join("a.ndjson"), b"a").unwrap();
        fs::write(scratch.path().join("b.ndjson"), b"b\n").unwrap();
        let manifest = build(scratch.path(), &order, "test", 3).unwrap();
        assert_eq!(manifest.chunks[0].file, "b.ndjson");
        assert_eq!(manifest.chunks[0].bytes, 2);
        assert_eq!(manifest.chunks[0].sha256, hex(&Sha256::digest(b"b\n")));
        assert_eq!(manifest.chunks[1].file, "a.ndjson");
        assert_eq!(
            manifest.chunks[1].sha256,
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb"
        );
    }

    #[test]
    fn refuses_cap_before_content_and_refuses_names_outside_the_dir() {
        let scratch = tempfile::tempdir().unwrap();
        let order = scratch.path().join("order");
        fs::write(scratch.path().join("a.ndjson"), b"a\n").unwrap();
        fs::write(&order, "a.ndjson\n").unwrap();
        assert!(
            build(scratch.path(), &order, "test", 1)
                .err()
                .unwrap()
                .to_string()
                .contains("no chunk content was read")
        );
        for names in [
            "../a.ndjson\n",
            "/a.ndjson\n",
            "a.ndjson\na.ndjson\n",
            "a.jsonl\n",
        ] {
            fs::write(&order, names).unwrap();
            assert!(build(scratch.path(), &order, "test", 3).is_err());
        }
        std::os::unix::fs::symlink("a.ndjson", scratch.path().join("linked.ndjson")).unwrap();
        fs::write(&order, "linked.ndjson\n").unwrap();
        assert!(build(scratch.path(), &order, "test", 3).is_err());
    }

    #[test]
    fn detects_replacement_or_size_change_between_admission_and_hash() {
        let scratch = tempfile::tempdir().unwrap();
        let chunk = scratch.path().join("a.ndjson");
        fs::write(&chunk, b"short").unwrap();
        let stamp = Stamp::file(fs::metadata(&chunk).unwrap()).unwrap();
        fs::write(&chunk, b"longer than the admitted length").unwrap();
        let root = File::open(scratch.path()).unwrap();
        let result = fingerprint(&root, "a.ndjson".into(), stamp, &mut [0; 32]);
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("changed before hashing")
        );
    }
}
