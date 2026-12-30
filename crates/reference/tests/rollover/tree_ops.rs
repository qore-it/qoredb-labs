//! Seal, path-copy, verify and switch persistent radix selector roots.

use super::codec::Ordinal;
use super::files::{read_leaf_unit, read_node, read_root, write_node, write_root_at};
use super::format::{Format, Record, Unit, logical_digest};
use super::schema::{Pin, RUN_SIZE, Refusal, Token, locate, safe_relative};
use super::tree::{
    LeafEntry, Node, NodeAddr, RADIX, ROOT_FILE, RootMeta, STAGED_ROOT_FILE, Slot, TreeWork,
    digit_at, height_for_segments, locate_entry, pow4, prefix_at, read_segment,
};
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

fn empty_slots() -> Vec<Option<Slot>> {
    vec![None; RADIX]
}

pub fn seal_unit(
    root: &Path,
    domain: &str,
    segment: Ordinal,
    format: Format,
    path: &str,
    records: &[Record],
    work: &mut TreeWork,
) -> Result<LeafEntry, Refusal> {
    let relative = safe_relative(path).ok_or(Refusal::InvalidPath)?;
    let unit = Unit {
        domain: domain.to_owned(),
        segment,
        format,
        records: records.to_vec(),
    };
    let (bytes, digest) = unit.encode()?;
    let logical = logical_digest(domain, segment, records)?;
    let target = root.join(relative);
    super::files::write_fresh(root, &target, &bytes)?;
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

pub fn create_tree(
    root: &Path,
    domain: &str,
    format: Format,
    path: &str,
    records: &[Record],
    work: &mut TreeWork,
) -> Result<(RootMeta, LeafEntry), Refusal> {
    let entry = seal_unit(root, domain, Ordinal::ZERO, format, path, records, work)?;
    let mut slots = empty_slots();
    slots[0] = Some(Slot::Unit(entry.clone()));
    let node = Node {
        domain: domain.to_owned(),
        level: 1,
        prefix: Ordinal::ZERO,
        slots,
    };
    let (root_path, root_digest, root_bytes) = write_node(root, 1, &node, work)?;
    let meta = RootMeta {
        revision: 1,
        domain: domain.to_owned(),
        height: 1,
        segments: 1,
        records: records.len() as u64,
        root_path,
        root_digest,
        root_bytes,
    };
    meta.validate(domain)?;
    if root.join(ROOT_FILE).try_exists()? {
        return Err(Refusal::StaleSelection);
    }
    verify_candidate(root, domain, &meta, Ordinal::ZERO, records, work)?;
    write_root_at(root, ROOT_FILE, &meta, false, work)?;
    work.leaf_updates += 1;
    work.path_copies += 1;
    Ok((meta, entry))
}

fn collect_path(
    root: &Path,
    domain: &str,
    meta: &RootMeta,
    segment: Ordinal,
    work: &mut TreeWork,
) -> Result<Vec<Option<Node>>, Refusal> {
    let mut old_nodes = vec![None; meta.height as usize + 1];
    let mut addr = NodeAddr {
        path: meta.root_path.clone(),
        digest: meta.root_digest,
        bytes: meta.root_bytes,
        level: meta.height,
        prefix: Ordinal::ZERO,
    };
    loop {
        let node = read_node(root, domain, &addr, work)?;
        let digit = digit_at(segment, addr.level)?;
        let child = node.slots[digit].clone();
        old_nodes[addr.level as usize] = Some(node);
        if addr.level == 1 {
            break;
        }
        let Some(Slot::Child {
            path,
            digest,
            bytes,
        }) = child
        else {
            break;
        };
        let prefix = Ordinal(addr.prefix.0 + digit as u128 * pow4(addr.level - 1)?);
        addr = NodeAddr {
            path,
            digest,
            bytes,
            level: addr.level - 1,
            prefix,
        };
    }
    Ok(old_nodes)
}

fn stage_put_inner(
    root: &Path,
    domain: &str,
    old: &RootMeta,
    entry: LeafEntry,
    work: &mut TreeWork,
) -> Result<RootMeta, Refusal> {
    old.validate(domain)?;
    if entry.segment.0 > old.segments as u128 {
        return Err(Refusal::Gap);
    }
    let adding = entry.segment.0 == old.segments as u128;
    let segments = if adding {
        old.segments.checked_add(1).ok_or(Refusal::Overflow)?
    } else {
        old.segments
    };
    let height = height_for_segments(segments)?;
    let revision = old.revision.checked_add(1).ok_or(Refusal::Overflow)?;
    let (root_path, root_digest, root_bytes) = if height > old.height {
        if height != old.height + 1 {
            return Err(Refusal::WrongLevel);
        }
        let mut slots = empty_slots();
        slots[digit_at(entry.segment, 1)?] = Some(Slot::Unit(entry.clone()));
        let leaf = Node {
            domain: domain.to_owned(),
            level: 1,
            prefix: prefix_at(entry.segment, 1)?,
            slots,
        };
        let mut lower = write_node(root, revision, &leaf, work)?;
        for level in 2..height {
            let mut slots = empty_slots();
            slots[digit_at(entry.segment, level)?] = Some(Slot::Child {
                path: lower.0.clone(),
                digest: lower.1,
                bytes: lower.2,
            });
            let node = Node {
                domain: domain.to_owned(),
                level,
                prefix: prefix_at(entry.segment, level)?,
                slots,
            };
            lower = write_node(root, revision, &node, work)?;
        }
        let mut root_slots = empty_slots();
        root_slots[0] = Some(Slot::Child {
            path: old.root_path.clone(),
            digest: old.root_digest,
            bytes: old.root_bytes,
        });
        let top_digit = digit_at(entry.segment, height)?;
        if top_digit == 0 {
            return Err(Refusal::WrongNode);
        }
        root_slots[top_digit] = Some(Slot::Child {
            path: lower.0,
            digest: lower.1,
            bytes: lower.2,
        });
        let node = Node {
            domain: domain.to_owned(),
            level: height,
            prefix: Ordinal::ZERO,
            slots: root_slots,
        };
        write_node(root, revision, &node, work)?
    } else {
        let old_nodes = collect_path(root, domain, old, entry.segment, work)?;
        if !adding && old_nodes[1].is_none() {
            return Err(Refusal::Gap);
        }
        let mut lower: Option<(String, [u8; 32], u64)> = None;
        for level in 1..=height {
            let prefix = prefix_at(entry.segment, level)?;
            let mut slots = match &old_nodes[level as usize] {
                Some(node) => node.slots.clone(),
                None => empty_slots(),
            };
            let digit = digit_at(entry.segment, level)?;
            if level == 1 {
                slots[digit] = Some(Slot::Unit(entry.clone()));
            } else {
                let (path, digest, bytes) = lower.as_ref().ok_or(Refusal::WrongNode)?;
                slots[digit] = Some(Slot::Child {
                    path: path.clone(),
                    digest: *digest,
                    bytes: *bytes,
                });
            }
            let node = Node {
                domain: domain.to_owned(),
                level,
                prefix,
                slots,
            };
            lower = Some(write_node(root, revision, &node, work)?);
        }
        lower.ok_or(Refusal::WrongNode)?
    };
    let records = segments
        .checked_mul(RUN_SIZE as u64)
        .ok_or(Refusal::Overflow)?;
    let candidate = RootMeta {
        revision,
        domain: domain.to_owned(),
        height,
        segments,
        records,
        root_path,
        root_digest,
        root_bytes,
    };
    candidate.validate(domain)?;
    Ok(candidate)
}

pub fn stage_put(
    root: &Path,
    domain: &str,
    old: &RootMeta,
    entry: LeafEntry,
    work: &mut TreeWork,
) -> Result<RootMeta, Refusal> {
    let before = work.node_writes;
    let candidate = stage_put_inner(root, domain, old, entry, work)?;
    work.path_copies += work.node_writes - before;
    work.leaf_updates += 1;
    if candidate.height > old.height {
        work.root_level_increases += 1;
    }
    Ok(candidate)
}

pub fn write_staged_root(
    root: &Path,
    domain: &str,
    candidate: &RootMeta,
    work: &mut TreeWork,
) -> Result<(), Refusal> {
    candidate.validate(domain)?;
    write_root_at(root, STAGED_ROOT_FILE, candidate, true, work)
}

pub fn verify_candidate(
    root: &Path,
    domain: &str,
    candidate: &RootMeta,
    segment: Ordinal,
    expected: &[Record],
    work: &mut TreeWork,
) -> Result<(), Refusal> {
    candidate.validate(domain)?;
    let entry = locate_entry(root, domain, candidate, segment, work)?;
    let records = read_leaf_unit(root, domain, &entry, work)?;
    if records != expected {
        return Err(Refusal::ContentMismatch);
    }
    Ok(())
}

pub fn try_commit(
    root: &Path,
    domain: &str,
    candidate: &RootMeta,
    segment: Ordinal,
    expected: &[Record],
    work: &mut TreeWork,
) -> Result<(), Refusal> {
    let validate = super::transition::check(root, domain, candidate, segment, work)
        .and_then(|()| verify_candidate(root, domain, candidate, segment, expected, work));
    if let Err(error) = validate {
        work.failed_selections += 1;
        return Err(error);
    }
    write_root_at(root, ROOT_FILE, candidate, false, work)?;
    work.selections += 1;
    Ok(())
}

pub fn retire_unit(root: &Path, path: &str, work: &mut TreeWork) -> Result<(), Refusal> {
    let relative = safe_relative(path).ok_or(Refusal::InvalidPath)?;
    fs::remove_file(root.join(relative)).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Refusal::MissingSelectedFile(path.to_owned())
        } else {
            Refusal::from(error)
        }
    })?;
    work.retirements += 1;
    Ok(())
}

pub struct TreeStore {
    pub root: PathBuf,
    pub domain: String,
    pub meta: RootMeta,
}

impl TreeStore {
    pub fn open(root: &Path, domain: &str, work: &mut TreeWork) -> Result<Self, Refusal> {
        let meta = read_root(root, domain, work)?;
        Ok(Self {
            root: root.to_path_buf(),
            domain: domain.to_owned(),
            meta,
        })
    }

    pub fn head(&self) -> Ordinal {
        Ordinal(self.meta.records as u128)
    }

    pub fn segment(
        &self,
        segment: Ordinal,
        work: &mut TreeWork,
    ) -> Result<(LeafEntry, Vec<Record>), Refusal> {
        read_segment(&self.root, &self.domain, &self.meta, segment, work)
    }

    pub fn read_record(
        &self,
        seq: Ordinal,
        work: &mut TreeWork,
    ) -> Result<Option<Record>, Refusal> {
        if seq >= self.head() {
            return Ok(None);
        }
        let (segment, slot) = locate(seq);
        let (_, records) = self.segment(segment, work)?;
        let slot = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
        let record = records.get(slot).ok_or(Refusal::Gap)?.clone();
        if record.seq != seq {
            return Err(Refusal::BadOrder);
        }
        Ok(Some(record))
    }

    // Deliver whole transactions from at most one pack. Only the
    // caller's acknowledged continuation is reused on a new root.
    pub fn resume(
        &self,
        token: &Token,
        work: &mut TreeWork,
    ) -> Result<(Vec<Record>, Token), Refusal> {
        if token.domain != self.domain {
            return Err(Refusal::ForeignToken);
        }
        let head = self.head();
        if token.next_seq > head {
            return Err(Refusal::StaleToken);
        }
        if token.next_seq == head {
            return Ok((vec![], token.clone()));
        }
        let (segment, slot) = locate(token.next_seq);
        let (_, mut records) = self.segment(segment, work)?;
        let start = usize::try_from(slot).map_err(|_| Refusal::Overflow)?;
        if records.get(start).is_none_or(|r| r.seq != token.next_seq) {
            return Err(Refusal::Gap);
        }
        let out = records.split_off(start);
        let at = token
            .next_seq
            .checked_add(out.len() as u128)
            .ok_or(Refusal::Overflow)?;
        if at > head {
            return Err(Refusal::BeyondHead);
        }
        Ok((
            out,
            Token {
                domain: self.domain.clone(),
                next_seq: at,
            },
        ))
    }

    pub fn view_through(
        &self,
        pin: &Pin,
        work: &mut TreeWork,
    ) -> Result<BTreeMap<String, String>, Refusal> {
        if pin.domain != self.domain {
            return Err(Refusal::ForeignToken);
        }
        if pin.through > self.head() {
            return Err(Refusal::StaleToken);
        }
        let mut state = BTreeMap::new();
        let mut at = Ordinal::ZERO;
        while at < pin.through {
            let (segment, start_slot) = locate(at);
            let (_, records) = self.segment(segment, work)?;
            let start = usize::try_from(start_slot).map_err(|_| Refusal::Overflow)?;
            let mut used = false;
            for record in records.iter().skip(start) {
                if at >= pin.through {
                    break;
                }
                for member in &record.members {
                    state.insert(member.key.clone(), member.value.clone());
                }
                at = at.checked_add(1).ok_or(Refusal::Overflow)?;
                used = true;
            }
            if !used && at < pin.through {
                return Err(Refusal::Gap);
            }
        }
        Ok(state)
    }

    pub fn lookup_request(
        &self,
        request: &str,
        intent: &str,
        work: &mut TreeWork,
    ) -> Result<Record, Refusal> {
        work.request_lookups += 1;
        for segment_index in 0..self.meta.segments {
            let (_, records) = self.segment(Ordinal(segment_index as u128), work)?;
            work.scanned_segments += 1;
            for record in records {
                work.scanned_records += 1;
                if record.request == request {
                    if record.intent != intent {
                        return Err(Refusal::ChangedIntent(request.to_owned()));
                    }
                    return Ok(record);
                }
            }
        }
        Err(Refusal::RequestNotFound)
    }
}
