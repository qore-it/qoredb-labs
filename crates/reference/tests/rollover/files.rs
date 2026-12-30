//! File-backed pointer, selector and immutable unit reads and writes.

use super::codec::Ordinal;
use super::codec::sha256;
use super::format::{Format, Record, Unit, logical_digest};
use super::schema::{
    Refusal, Selector, UnitDesc, Work, decode_pointer, encode_pointer, first_seq, safe_relative,
};
use super::tree::{LeafEntry, Node, NodeAddr, ROOT_FILE, RootMeta, TreeWork};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

pub fn selector_path(root: &Path, revision: u64) -> PathBuf {
    root.join("meta").join(format!("selector-{revision}.bin"))
}

pub fn read_pointer(root: &Path, work: &mut Work) -> Result<u64, Refusal> {
    let path = root.join("meta").join("current");
    let bytes = fs::read(path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelector
        } else {
            Refusal::from(error)
        }
    })?;
    work.pointer_reads += 1;
    work.pointer_bytes_read += bytes.len() as u64;
    decode_pointer(&bytes)
}

pub fn write_pointer(root: &Path, revision: u64, work: &mut Work) -> Result<(), Refusal> {
    let meta = root.join("meta");
    fs::create_dir_all(&meta)?;
    let bytes = encode_pointer(revision);
    let temporary = meta.join("current.tmp");
    fs::write(&temporary, &bytes)?;
    fs::rename(&temporary, meta.join("current"))?;
    work.pointer_writes += 1;
    work.pointer_bytes_written += bytes.len() as u64;
    Ok(())
}

pub fn write_selector_file(
    root: &Path,
    selector: &Selector,
    work: &mut Work,
) -> Result<(), Refusal> {
    let meta = root.join("meta");
    fs::create_dir_all(&meta)?;
    let bytes = selector.encode();
    fs::write(selector_path(root, selector.revision), &bytes)?;
    work.selector_writes += 1;
    work.selector_bytes_written += bytes.len() as u64;
    Ok(())
}

pub fn read_selector(
    root: &Path,
    revision: u64,
    domain: &str,
    expected_len: Option<usize>,
    work: &mut Work,
) -> Result<Selector, Refusal> {
    let path = selector_path(root, revision);
    let bytes = fs::read(path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelector
        } else {
            Refusal::from(error)
        }
    })?;
    work.selector_reads += 1;
    work.selector_bytes_read += bytes.len() as u64;
    let selector = Selector::decode(&bytes, revision)?;
    selector.validate(domain, expected_len)?;
    Ok(selector)
}

pub fn write_unit_file(
    root: &Path,
    domain: &str,
    segment: Ordinal,
    format: Format,
    path: &str,
    records: &[Record],
    work: &mut Work,
) -> Result<UnitDesc, Refusal> {
    let relative = safe_relative(path).ok_or(Refusal::InvalidPath)?;
    let unit = Unit {
        domain: domain.to_owned(),
        segment,
        format,
        records: records.to_vec(),
    };
    let (bytes, digest) = unit.encode()?;
    let target = root.join(relative);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&target, &bytes)?;
    work.unit_writes += 1;
    work.unit_bytes_written += bytes.len() as u64;
    Ok(UnitDesc {
        segment,
        format,
        path: path.to_owned(),
        digest,
        bytes: bytes.len() as u64,
        records: records.len() as u64,
    })
}

pub fn read_unit(
    root: &Path,
    domain: &str,
    desc: &UnitDesc,
    work: &mut Work,
) -> Result<Vec<Record>, Refusal> {
    let relative = safe_relative(&desc.path).ok_or(Refusal::InvalidPath)?;
    let bytes = fs::read(root.join(relative)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelectedFile(desc.path.clone())
        } else {
            Refusal::from(error)
        }
    })?;
    work.unit_reads += 1;
    work.unit_bytes_read += bytes.len() as u64;
    if bytes.len() as u64 != desc.bytes || sha256(&bytes) != desc.digest {
        return Err(Refusal::DigestMismatch);
    }
    let unit = Unit::decode(&bytes)?;
    if unit.domain != domain {
        return Err(Refusal::WrongDomain);
    }
    if unit.segment != desc.segment {
        return Err(Refusal::WrongSegment);
    }
    if unit.format != desc.format {
        return Err(Refusal::WrongFormat);
    }
    if unit.records.len() as u64 != desc.records {
        return Err(Refusal::WrongCount);
    }
    let start = first_seq(desc.segment)?;
    for (slot, record) in unit.records.iter().enumerate() {
        let expected = start.checked_add(slot as u128).ok_or(Refusal::Overflow)?;
        if record.seq != expected {
            return Err(Refusal::BadOrder);
        }
    }
    work.records_decoded += unit.records.len() as u64;
    Ok(unit.records)
}

pub fn node_path(revision: u64, level: u8, prefix: Ordinal) -> String {
    format!("tree/n{revision}/l{level}p{}.page", prefix.0)
}

pub fn write_fresh(root: &Path, path: &Path, bytes: &[u8]) -> Result<(), Refusal> {
    if !path.starts_with(root) {
        return Err(Refusal::InvalidPath);
    }
    let parent = path.parent().ok_or(Refusal::InvalidPath)?;
    fs::create_dir_all(parent)?;
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    for dir in parent.ancestors() {
        fs::File::open(dir)?.sync_all()?;
        if dir == root {
            break;
        }
    }
    Ok(())
}

pub fn write_node(
    root: &Path,
    revision: u64,
    node: &Node,
    work: &mut TreeWork,
) -> Result<(String, [u8; 32], u64), Refusal> {
    let bytes = node.encode();
    let first = node_path(revision, node.level, node.prefix);
    // An unselected candidate at this revision may already own the
    // original path. Never overwrite its bytes or a selected node.
    let mut path = first.clone();
    let mut attempt = 0u32;
    loop {
        match write_fresh(root, &root.join(&path), &bytes) {
            Err(Refusal::Io(ErrorKind::AlreadyExists)) => {
                attempt = attempt.checked_add(1).ok_or(Refusal::Overflow)?;
                path = format!("{first}.{attempt}");
            }
            other => {
                other?;
                break;
            }
        }
    }
    work.node_writes += 1;
    work.node_bytes_written += bytes.len() as u64;
    Ok((path, sha256(&bytes), bytes.len() as u64))
}

pub fn read_node(
    root: &Path,
    domain: &str,
    addr: &NodeAddr,
    work: &mut TreeWork,
) -> Result<Node, Refusal> {
    let relative = safe_relative(&addr.path).ok_or(Refusal::InvalidPath)?;
    let bytes = fs::read(root.join(relative)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelectedFile(addr.path.clone())
        } else {
            Refusal::from(error)
        }
    })?;
    work.node_reads += 1;
    work.node_bytes_read += bytes.len() as u64;
    if bytes.len() as u64 != addr.bytes || sha256(&bytes) != addr.digest {
        return Err(Refusal::DigestMismatch);
    }
    let node = Node::decode(&bytes)?;
    node.validate(domain, addr.level, addr.prefix)?;
    Ok(node)
}

pub fn read_root(root: &Path, domain: &str, work: &mut TreeWork) -> Result<RootMeta, Refusal> {
    let bytes = fs::read(root.join(ROOT_FILE)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelector
        } else {
            Refusal::from(error)
        }
    })?;
    work.root_reads += 1;
    work.root_bytes_read += bytes.len() as u64;
    let meta = RootMeta::decode(&bytes)?;
    meta.validate(domain)?;
    Ok(meta)
}

pub fn write_root_at(
    root: &Path,
    path: &str,
    meta: &RootMeta,
    staged: bool,
    work: &mut TreeWork,
) -> Result<(), Refusal> {
    let bytes = meta.encode();
    let target = root.join(path);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = target.with_extension("tmp");
    write_fresh(root, &temporary, &bytes)?;
    fs::rename(&temporary, &target)?;
    fs::File::open(target.parent().ok_or(Refusal::InvalidPath)?)?.sync_all()?;
    if staged {
        work.staged_root_writes += 1;
        work.staged_root_bytes_written += bytes.len() as u64;
    } else {
        work.root_writes += 1;
        work.root_bytes_written += bytes.len() as u64;
    }
    Ok(())
}

pub fn read_leaf_unit(
    root: &Path,
    domain: &str,
    entry: &LeafEntry,
    work: &mut TreeWork,
) -> Result<Vec<Record>, Refusal> {
    let relative = safe_relative(&entry.path).ok_or(Refusal::InvalidPath)?;
    let bytes = fs::read(root.join(relative)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelectedFile(entry.path.clone())
        } else {
            Refusal::from(error)
        }
    })?;
    work.unit_reads += 1;
    work.unit_bytes_read += bytes.len() as u64;
    work.leaf_reads += 1;
    if bytes.len() as u64 != entry.bytes || sha256(&bytes) != entry.digest {
        return Err(Refusal::DigestMismatch);
    }
    let unit = Unit::decode(&bytes)?;
    if unit.domain != domain {
        return Err(Refusal::WrongDomain);
    }
    if unit.segment != entry.segment {
        return Err(Refusal::WrongSegment);
    }
    if unit.format != entry.format {
        return Err(Refusal::WrongFormat);
    }
    if unit.records.len() as u64 != entry.records {
        return Err(Refusal::WrongCount);
    }
    if logical_digest(domain, entry.segment, &unit.records)? != entry.logical_digest {
        return Err(Refusal::LogicalDigestMismatch);
    }
    let start = first_seq(entry.segment)?;
    for (slot, record) in unit.records.iter().enumerate() {
        let expected = start.checked_add(slot as u128).ok_or(Refusal::Overflow)?;
        if record.seq != expected {
            return Err(Refusal::BadOrder);
        }
    }
    work.records_checked += unit.records.len() as u64;
    Ok(unit.records)
}
