//! File-backed immutable node and transaction pages with digest checks.

use super::codec::{Ordinal, sha256};
use super::format::{Format, Record, Unit, logical_digest};
use super::schema::{LeaseWork, Refusal, first_seq, safe_relative};
use super::tree::{LeafEntry, Node, NodeAddr, PageKind, PageRef};
use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

pub fn node_path(revision: u64, level: u8, prefix: Ordinal) -> String {
    format!("pages/n{revision}/l{level}p{}.page", prefix.0)
}

pub fn write_fresh(root: &Path, relative: &str, bytes: &[u8]) -> Result<(), Refusal> {
    let path = safe_relative(relative).ok_or(Refusal::InvalidPath)?;
    let target = root.join(path);
    if !target.starts_with(root) {
        return Err(Refusal::InvalidPath);
    }
    let parent = target.parent().ok_or(Refusal::InvalidPath)?;
    fs::create_dir_all(parent)?;
    let mut file = fs::File::create_new(&target)?;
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
    work: &mut LeaseWork,
) -> Result<(String, [u8; 32], u64), Refusal> {
    let bytes = node.encode();
    let first = node_path(revision, node.level, node.prefix);
    let mut path = first.clone();
    let mut attempt = 0u32;
    loop {
        match write_fresh(root, &path, &bytes) {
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

pub fn write_unit(
    root: &Path,
    domain: &str,
    segment: Ordinal,
    format: Format,
    path: &str,
    records: &[Record],
    work: &mut LeaseWork,
) -> Result<LeafEntry, Refusal> {
    if safe_relative(path).is_none() {
        return Err(Refusal::InvalidPath);
    }
    let unit = Unit {
        domain: domain.to_owned(),
        segment,
        format,
        records: records.to_vec(),
    };
    let (bytes, digest) = unit.encode()?;
    let logical = logical_digest(domain, segment, records)?;
    write_fresh(root, path, &bytes)?;
    work.unit_writes += 1;
    work.unit_bytes_written += bytes.len() as u64;
    Ok(LeafEntry {
        segment,
        format,
        path: path.to_owned(),
        digest,
        logical_digest: logical,
        bytes: bytes.len() as u64,
        records: records.len() as u64,
    })
}

pub fn read_bytes(root: &Path, relative: &str, work: &mut LeaseWork) -> Result<Vec<u8>, Refusal> {
    let path = safe_relative(relative).ok_or(Refusal::InvalidPath)?;
    fs::read(root.join(path)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            work.missing_selected_refusals += 1;
            Refusal::MissingSelectedFile(relative.to_owned())
        } else {
            Refusal::from(error)
        }
    })
}

pub fn read_node(
    root: &Path,
    domain: &str,
    addr: &NodeAddr,
    work: &mut LeaseWork,
) -> Result<Node, Refusal> {
    let bytes = read_bytes(root, &addr.path, work)?;
    work.node_reads += 1;
    work.node_bytes_read += bytes.len() as u64;
    if bytes.len() as u64 != addr.bytes || sha256(&bytes) != addr.digest {
        work.digest_refusals += 1;
        return Err(Refusal::DigestMismatch);
    }
    let node = Node::decode(&bytes)?;
    node.validate(domain, addr.level, addr.prefix)?;
    Ok(node)
}

fn validate_unit_bytes(
    bytes: &[u8],
    domain: &str,
    expected: &LeafEntry,
    work: &mut LeaseWork,
) -> Result<Vec<Record>, Refusal> {
    if bytes.len() as u64 != expected.bytes || sha256(bytes) != expected.digest {
        work.digest_refusals += 1;
        return Err(Refusal::DigestMismatch);
    }
    let unit = Unit::decode(bytes)?;
    if unit.domain != domain {
        return Err(Refusal::WrongDomain);
    }
    if unit.segment != expected.segment {
        return Err(Refusal::WrongSegment);
    }
    if unit.format != expected.format {
        return Err(Refusal::WrongFormat);
    }
    if unit.records.len() as u64 != expected.records {
        return Err(Refusal::WrongCount);
    }
    if logical_digest(domain, expected.segment, &unit.records)? != expected.logical_digest {
        return Err(Refusal::LogicalDigestMismatch);
    }
    let start = first_seq(expected.segment)?;
    for (slot, record) in unit.records.iter().enumerate() {
        let seq = start.checked_add(slot as u128).ok_or(Refusal::Overflow)?;
        if record.seq != seq {
            return Err(Refusal::BadOrder);
        }
    }
    Ok(unit.records)
}

pub fn read_unit_for_entry(
    root: &Path,
    domain: &str,
    expected: &LeafEntry,
    work: &mut LeaseWork,
) -> Result<Vec<Record>, Refusal> {
    let bytes = read_bytes(root, &expected.path, work)?;
    work.unit_reads += 1;
    work.unit_bytes_read += bytes.len() as u64;
    validate_unit_bytes(&bytes, domain, expected, work)
}

pub fn read_leased_page(
    root: &Path,
    page: &PageRef,
    work: &mut LeaseWork,
) -> Result<Vec<u8>, Refusal> {
    let bytes = match read_bytes(root, &page.path, work) {
        Ok(bytes) => bytes,
        Err(Refusal::MissingSelectedFile(path)) => return Err(Refusal::MissingLeasePage(path)),
        Err(other) => return Err(other),
    };
    match page.kind {
        PageKind::Node => {
            work.node_reads += 1;
            work.node_bytes_read += bytes.len() as u64;
        }
        PageKind::Unit => {
            work.unit_reads += 1;
            work.unit_bytes_read += bytes.len() as u64;
        }
    }
    if bytes.len() as u64 != page.bytes || sha256(&bytes) != page.digest {
        work.digest_refusals += 1;
        return Err(Refusal::DigestMismatch);
    }
    Ok(bytes)
}

pub fn decode_leased_unit(
    bytes: &[u8],
    domain: &str,
    segment: Ordinal,
    work: &mut LeaseWork,
) -> Result<Vec<Record>, Refusal> {
    let unit = Unit::decode(bytes)?;
    if unit.domain != domain {
        return Err(Refusal::WrongDomain);
    }
    if unit.segment != segment {
        return Err(Refusal::WrongSegment);
    }
    let start = first_seq(segment)?;
    for (slot, record) in unit.records.iter().enumerate() {
        let seq = start.checked_add(slot as u128).ok_or(Refusal::Overflow)?;
        if record.seq != seq {
            return Err(Refusal::BadOrder);
        }
    }
    if unit.records.is_empty() {
        return Err(Refusal::WrongCount);
    }
    let _ = work;
    Ok(unit.records)
}

pub fn remove_page(root: &Path, relative: &str, work: &mut LeaseWork) -> Result<u64, Refusal> {
    let path = safe_relative(relative).ok_or(Refusal::InvalidPath)?;
    let target = root.join(path);
    let bytes = match fs::metadata(&target) {
        Ok(meta) => meta.len(),
        Err(error) if error.kind() == ErrorKind::NotFound => 0,
        Err(error) => return Err(Refusal::from(error)),
    };
    match fs::remove_file(&target) {
        Ok(()) => {
            work.retirements += 1;
            work.retire_bytes_freed += bytes;
            Ok(bytes)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(0),
        Err(error) => Err(Refusal::from(error)),
    }
}
