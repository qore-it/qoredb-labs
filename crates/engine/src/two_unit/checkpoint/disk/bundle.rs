//! One durable journal object serving two adjacent, independently framed deltas.
//!
//! The 52-byte header is `magic ++ first_index (u64 BE) ++ first_len (u32 BE) ++
//! second_len (u32 BE) ++ SHA-256`; both delta names are hard links to the file.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

use super::super::MAX_DELTA_BYTES;
#[cfg(test)]
use super::regular_file;
use super::{checked, delta_path, fresh_file, remove_if_exists, sign};
use crate::{Error, Result};

pub(super) const HEADER_BYTES: u64 = 52;

const MAGIC: &[u8] = b"QJB1";

pub(super) fn write(root: &Path, first_index: u64, first: &[u8], second: &[u8]) -> Result<()> {
    let first_len = staged_len(first)?;
    let second_len = staged_len(second)?;
    let second_index = first_index
        .checked_add(1)
        .ok_or(Error::Limit("journal bundle index is exhausted"))?;
    let mut header = Vec::with_capacity(HEADER_BYTES as usize);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&first_index.to_be_bytes());
    header.extend_from_slice(&first_len.to_be_bytes());
    header.extend_from_slice(&second_len.to_be_bytes());
    sign(&mut header, HEADER_BYTES as usize)?;

    #[cfg(test)]
    let _journal = crate::ack_trace::Span::new(crate::ack_trace::Phase::Journal);
    let first_path = delta_path(root, first_index);
    let second_path = delta_path(root, second_index);
    let mut file = fresh_file(&first_path)?;
    file.write_all(&header)?;
    file.write_all(first)?;
    #[cfg(test)]
    super::super::reach(super::super::CheckpointCrash::DuringJournalBundle);
    file.write_all(second)?;
    remove_if_exists(&second_path)?;
    fs::hard_link(&first_path, &second_path)?;
    {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::JournalFileSync);
        file.sync_all()?;
    }
    drop(file);
    let dir = File::open(root)?;
    {
        #[cfg(test)]
        let _span = crate::ack_trace::Span::new(crate::ack_trace::Phase::JournalDirSync);
        dir.sync_all()?;
    }
    Ok(())
}

/// Returns the encoded bytes of the requested member and the bytes a replay must charge.
pub(super) fn read_record(file: File, index: u64) -> Result<(Vec<u8>, u64)> {
    let mut prefix = [0u8; 4];
    read_exact_at(&file, &mut prefix, 0, "truncated checkpoint record")?;
    if prefix == MAGIC {
        let mut header = [0u8; HEADER_BYTES as usize];
        header[..4].copy_from_slice(&prefix);
        read_exact_at(
            &file,
            &mut header[4..],
            4,
            "truncated journal bundle header",
        )?;
        let (first_index, first_len, second_len) =
            validated_layout(&header, file.metadata()?.len())?;
        let (offset, len) = if index == first_index {
            (0, first_len)
        } else if first_index.checked_add(1) == Some(index) {
            (first_len, second_len)
        } else {
            return Err(Error::Corrupt(
                "journal bundle does not hold the requested index",
            ));
        };
        let mut bytes = vec![0u8; len as usize];
        read_exact_at(
            &file,
            &mut bytes,
            HEADER_BYTES + offset,
            "truncated journal bundle member",
        )?;
        return Ok((bytes, HEADER_BYTES + len));
    }
    let len = file.metadata()?.len();
    if len > MAX_DELTA_BYTES as u64 {
        return Err(Error::Corrupt("checkpoint record exceeds read bound"));
    }
    if len < 4 {
        return Err(Error::Corrupt("truncated checkpoint record"));
    }
    let mut bytes = vec![0u8; len as usize];
    bytes[..4].copy_from_slice(&prefix);
    read_exact_at(&file, &mut bytes[4..], 4, "truncated checkpoint record")?;
    Ok((bytes, len))
}

#[cfg(test)]
pub(super) fn replay_sizes(root: &Path, first_index: u64) -> Result<[u64; 2]> {
    let file = regular_file(&delta_path(root, first_index))?;
    let (header_index, first_len, second_len) = layout(&file)?;
    if header_index != first_index {
        return Err(Error::Corrupt("journal bundle header index mismatch"));
    }
    Ok([HEADER_BYTES + first_len, HEADER_BYTES + second_len])
}

#[cfg(test)]
fn layout(file: &File) -> Result<(u64, u64, u64)> {
    let mut header = [0u8; HEADER_BYTES as usize];
    read_exact_at(file, &mut header, 0, "truncated journal bundle header")?;
    validated_layout(&header, file.metadata()?.len())
}

fn validated_layout(
    header: &[u8; HEADER_BYTES as usize],
    file_len: u64,
) -> Result<(u64, u64, u64)> {
    let (first_index, first_len, second_len) = parse_header(header)?;
    first_index
        .checked_add(1)
        .ok_or(Error::Corrupt("journal bundle index is exhausted"))?;
    let first_len = bounded_member(first_len)?;
    let second_len = bounded_member(second_len)?;
    let total = HEADER_BYTES
        .checked_add(first_len)
        .and_then(|len| len.checked_add(second_len))
        .ok_or(Error::Corrupt("journal bundle length overflows"))?;
    if file_len != total {
        return Err(Error::Corrupt(
            "journal bundle length does not match its header",
        ));
    }
    Ok((first_index, first_len, second_len))
}

fn parse_header(header: &[u8; HEADER_BYTES as usize]) -> Result<(u64, u32, u32)> {
    if !header.starts_with(MAGIC) {
        return Err(Error::Corrupt("unknown journal bundle header"));
    }
    let body = checked(header, MAGIC)?;
    let first_index = u64::from_be_bytes(body[..8].try_into().expect("eight bytes"));
    let first_len = u32::from_be_bytes(body[8..12].try_into().expect("four bytes"));
    let second_len = u32::from_be_bytes(body[12..16].try_into().expect("four bytes"));
    Ok((first_index, first_len, second_len))
}

fn staged_len(bytes: &[u8]) -> Result<u32> {
    if !(1..=MAX_DELTA_BYTES).contains(&bytes.len()) {
        return Err(Error::Limit("journal bundle member exceeds its byte bound"));
    }
    Ok(u32::try_from(bytes.len()).expect("bounded journal member"))
}

fn bounded_member(len: u32) -> Result<u64> {
    let len = u64::from(len);
    if !(1..=MAX_DELTA_BYTES as u64).contains(&len) {
        return Err(Error::Corrupt(
            "journal bundle member exceeds its byte bound",
        ));
    }
    Ok(len)
}

fn read_exact_at(
    file: &File,
    bytes: &mut [u8],
    offset: u64,
    truncated: &'static str,
) -> Result<()> {
    match file.read_exact_at(bytes, offset) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
            Err(Error::Corrupt(truncated))
        }
        Err(error) => Err(Error::Io(error)),
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;

    #[test]
    fn aliased_names_read_each_member() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let first = vec![0xa1; 12];
        let second = vec![0xb2; 7];
        let first_path = delta_path(root, 5);
        let second_path = delta_path(root, 6);
        fs::write(&first_path, b"stale first").unwrap();
        fs::write(&second_path, b"stale second").unwrap();
        write(root, 5, &first, &second).unwrap();

        assert_eq!(
            fs::metadata(&first_path).unwrap().ino(),
            fs::metadata(&second_path).unwrap().ino()
        );
        assert_eq!(
            fs::metadata(&first_path).unwrap().len(),
            HEADER_BYTES + first.len() as u64 + second.len() as u64
        );

        let (bytes, read) = read_record(regular_file(&first_path).unwrap(), 5).unwrap();
        assert_eq!(bytes, first);
        assert_eq!(read, HEADER_BYTES + first.len() as u64);
        let (bytes, read) = read_record(regular_file(&second_path).unwrap(), 6).unwrap();
        assert_eq!(bytes, second);
        assert_eq!(read, HEADER_BYTES + second.len() as u64);

        assert_eq!(
            replay_sizes(root, 5).unwrap(),
            [HEADER_BYTES + 12, HEADER_BYTES + 7]
        );

        fs::remove_file(&first_path).unwrap();
        let (bytes, _) = read_record(regular_file(&second_path).unwrap(), 6).unwrap();
        assert_eq!(bytes, second);
        let (bytes, _) = read_record(regular_file(&second_path).unwrap(), 5).unwrap();
        assert_eq!(bytes, first);
    }

    #[test]
    fn refuses_a_non_adjacent_index() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, 5, &[1; 4], &[2; 4]).unwrap();
        let file = regular_file(&delta_path(root, 5)).unwrap();
        assert!(matches!(read_record(file, 7), Err(Error::Corrupt(_))));
    }

    #[test]
    fn refuses_a_tampered_header() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, 5, &[1; 4], &[2; 4]).unwrap();
        let path = delta_path(root, 5);
        let mut bytes = fs::read(&path).unwrap();
        bytes[HEADER_BYTES as usize - 1] ^= 0xff;
        fs::write(&path, &bytes).unwrap();
        assert!(matches!(
            read_record(regular_file(&path).unwrap(), 5),
            Err(Error::Corrupt(_))
        ));
    }

    #[test]
    fn refuses_truncated_bundles() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        write(root, 5, &[1; 4], &[2; 6]).unwrap();
        let path = delta_path(root, 5);
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
        assert!(matches!(
            read_record(regular_file(&path).unwrap(), 5),
            Err(Error::Corrupt(_))
        ));

        fs::write(&path, &bytes[..HEADER_BYTES as usize - 2]).unwrap();
        assert!(matches!(
            read_record(regular_file(&path).unwrap(), 5),
            Err(Error::Corrupt(_))
        ));
    }

    #[test]
    fn refuses_unbounded_members_without_writing() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        assert!(matches!(write(root, 0, &[], &[1]), Err(Error::Limit(_))));
        let oversized = vec![0; MAX_DELTA_BYTES + 1];
        assert!(matches!(
            write(root, 0, &oversized, &[1]),
            Err(Error::Limit(_))
        ));
        assert!(matches!(
            write(root, u64::MAX, &[1], &[2]),
            Err(Error::Limit(_))
        ));
        assert!(!delta_path(root, 0).exists());
    }

    #[test]
    fn legacy_records_stay_bounded() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = delta_path(root, 3);
        fs::write(&path, b"QCD1legacy").unwrap();
        let (bytes, read) = read_record(regular_file(&path).unwrap(), 3).unwrap();
        assert_eq!(bytes, b"QCD1legacy");
        assert_eq!(read, 10);

        fs::write(&path, vec![0; MAX_DELTA_BYTES + 1]).unwrap();
        assert!(matches!(
            read_record(regular_file(&path).unwrap(), 3),
            Err(Error::Corrupt(_))
        ));
    }
}
