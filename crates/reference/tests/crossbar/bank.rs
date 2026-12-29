use super::{Address, Entry};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{File, OpenOptions},
    os::unix::fs::FileExt,
    path::Path,
};

const PIECE: usize = 1 << 20;
const WIRE: usize = 16 << 20;
const LEVELS: usize = 32;

#[derive(Serialize)]
pub(super) struct Floors {
    pub pointer_bytes: u64,
    pub interior_bytes: u64,
    pub paths_per_bank: u64,
}

pub(super) fn floors() -> Floors {
    // Keep required JSON syntax, omit only the variable separator value.
    let left = Pointer {
        offset: 0,
        len: 1,
        sha256_hex: sha256_hex(b"a"),
    };
    let right = Pointer {
        offset: 1,
        len: 1,
        sha256_hex: sha256_hex(b"b"),
    };
    let split = Address::Position(true, 1);
    let pointer_bytes = serde_json::to_vec(&left).unwrap().len() as u64;
    let omitted = serde_json::to_vec(&split).unwrap().len();
    let node = Node::Interior { split, left, right };
    Floors {
        pointer_bytes,
        interior_bytes: (serde_json::to_vec(&node).unwrap().len() - omitted) as u64,
        paths_per_bank: 1 << (LEVELS - 1),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct Pointer {
    pub(super) offset: u64,
    pub(super) len: u64,
    pub(super) sha256_hex: String,
}

pub(super) type Wire = Vec<u8>;
type Checked = (Option<(Address, Entry)>, Vec<Vec<u8>>);

#[derive(Serialize, Deserialize)]
enum Node {
    Leaf(Option<(Address, Entry)>),
    Interior {
        split: Address,
        left: Pointer,
        right: Pointer,
    },
}

pub(super) struct Builder {
    file: File,
    offset: u64,
}

impl Builder {
    pub(super) fn create(path: &Path) -> Self {
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .expect("create immutable bank");
        Self { file, offset: 0 }
    }

    pub(super) fn body(&mut self, bytes: &[u8]) -> Pointer {
        assert!(bytes.len() <= PIECE, "body exceeds cap");
        self.append(bytes)
    }

    pub(super) fn finish(mut self, rows: BTreeMap<Address, Entry>) -> Pointer {
        let rows: Vec<_> = rows.into_iter().collect();
        let root = self.directory(&rows);
        self.file.sync_all().expect("sync immutable bank");
        root
    }

    fn append(&mut self, bytes: &[u8]) -> Pointer {
        let end = self
            .offset
            .checked_add(bytes.len() as u64)
            .expect("bank offset overflow");
        self.file
            .write_all_at(bytes, self.offset)
            .expect("append immutable bank");
        let pointer = Pointer {
            offset: self.offset,
            len: bytes.len() as u64,
            sha256_hex: sha256_hex(bytes),
        };
        self.offset = end;
        pointer
    }

    fn directory(&mut self, rows: &[(Address, Entry)]) -> Pointer {
        let node = if rows.is_empty() {
            Node::Leaf(None)
        } else if rows.len() == 1 {
            Node::Leaf(Some((rows[0].0.clone(), rows[0].1.clone())))
        } else {
            let mid = rows.len() / 2;
            let left = self.directory(&rows[..mid]);
            let right = self.directory(&rows[mid..]);
            Node::Interior {
                split: rows[mid].0.clone(),
                left,
                right,
            }
        };
        let raw = serde_json::to_vec(&node).expect("encode directory node");
        assert!(raw.len() <= PIECE, "node exceeds cap");
        self.append(&raw)
    }
}

fn valid_ptr(pointer: &Pointer, cap: usize) -> Result<usize, String> {
    if pointer.len > cap as u64 {
        return Err("pointer length exceeds cap".into());
    }
    pointer
        .offset
        .checked_add(pointer.len)
        .ok_or("pointer range overflow")?;
    Ok(pointer.len as usize)
}

fn read_ptr(file: &File, pointer: &Pointer, cap: usize) -> Result<Vec<u8>, String> {
    let len = valid_ptr(pointer, cap)?;
    let mut raw = vec![0u8; len];
    file.read_exact_at(&mut raw, pointer.offset)
        .map_err(|error| format!("read at {}: {error}", pointer.offset))?;
    if sha256_hex(&raw) != pointer.sha256_hex {
        return Err("payload digest mismatch".into());
    }
    Ok(raw)
}

fn node(raw: &[u8]) -> Result<Node, String> {
    let node: Node =
        serde_json::from_slice(raw).map_err(|_| "malformed directory node".to_string())?;
    if let Node::Interior { left, right, .. } = &node {
        valid_ptr(left, PIECE)?;
        valid_ptr(right, PIECE)?;
        if left == right {
            return Err("duplicate directory children".into());
        }
    }
    Ok(node)
}

fn within(key: &Address, lo: Option<&Address>, hi: Option<&Address>) -> bool {
    if lo.is_some_and(|bound| key < bound) {
        return false;
    }
    if hi.is_some_and(|bound| key >= bound) {
        return false;
    }
    true
}

fn push_frame(wire: &mut Wire, raw: &[u8]) -> Result<(), String> {
    if raw.len() > PIECE || wire.len().saturating_add(4 + raw.len()) > WIRE {
        return Err("frame exceeds wire cap".into());
    }
    wire.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    wire.extend_from_slice(raw);
    Ok(())
}

fn next_frame<'a>(wire: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let rest = wire.get(*pos..).ok_or("frame offset overflow")?;
    if rest.len() < 4 {
        return Err("truncated frame length".into());
    }
    let len = u32::from_le_bytes(rest[..4].try_into().unwrap()) as usize;
    if len > PIECE {
        return Err("frame exceeds cap".into());
    }
    let end = 4usize.checked_add(len).ok_or("frame size overflow")?;
    if rest.len() < end {
        return Err("truncated frame".into());
    }
    *pos += end;
    Ok(&rest[4..end])
}

pub(super) fn answer(
    file: &File,
    root: &Pointer,
    target: &Address,
    select: impl Fn(&Address, &Entry) -> Vec<Pointer>,
) -> Result<Wire, String> {
    let mut wire = Wire::new();
    let mut pointer = root.clone();
    for _ in 0..LEVELS {
        let raw = read_ptr(file, &pointer, PIECE)?;
        push_frame(&mut wire, &raw)?;
        match node(&raw)? {
            Node::Interior { split, left, right } => {
                pointer = if target < &split { left } else { right };
            }
            Node::Leaf(record) => {
                if let Some((key, entry)) = record {
                    for body in select(&key, &entry) {
                        let raw = read_ptr(file, &body, PIECE)?;
                        push_frame(&mut wire, &raw)?;
                    }
                }
                return Ok(wire);
            }
        }
    }
    Err("directory exceeds level cap".into())
}

pub(super) fn check(
    root: &Pointer,
    target: &Address,
    wire: &[u8],
    select: impl Fn(&Address, &Entry) -> Vec<Pointer>,
) -> Result<Checked, String> {
    if wire.len() > WIRE {
        return Err("wire exceeds cap".into());
    }
    let mut pos = 0usize;
    let mut pointer = root.clone();
    let mut lo: Option<Address> = None;
    let mut hi: Option<Address> = None;
    let mut level = 0usize;
    loop {
        if level >= LEVELS {
            return Err("directory exceeds level cap".into());
        }
        level += 1;
        let len = valid_ptr(&pointer, PIECE)?;
        let raw = next_frame(wire, &mut pos)?;
        if raw.len() != len || sha256_hex(raw) != pointer.sha256_hex {
            return Err("node proof mismatch".into());
        }
        match node(raw)? {
            Node::Interior { split, left, right } => {
                if !within(&split, lo.as_ref(), hi.as_ref()) {
                    return Err("split out of range".into());
                }
                pointer = if target < &split {
                    hi = Some(split);
                    left
                } else {
                    lo = Some(split);
                    right
                };
            }
            Node::Leaf(record) => {
                let (record, bodies) = match record {
                    None => {
                        if level != 1 || lo.is_some() || hi.is_some() {
                            return Err("empty leaf out of place".into());
                        }
                        (None, Vec::new())
                    }
                    Some((key, entry)) => {
                        if !within(&key, lo.as_ref(), hi.as_ref()) {
                            return Err("leaf key out of range".into());
                        }
                        let selected = select(&key, &entry);
                        let mut bodies = Vec::with_capacity(selected.len());
                        for body in selected {
                            let len = valid_ptr(&body, PIECE)?;
                            let raw = next_frame(wire, &mut pos)?;
                            if raw.len() != len || sha256_hex(raw) != body.sha256_hex {
                                return Err("body proof mismatch".into());
                            }
                            bodies.push(raw.to_vec());
                        }
                        (Some((key, entry)), bodies)
                    }
                };
                if pos != wire.len() {
                    return Err("trailing wire data".into());
                }
                return Ok((record, bodies));
            }
        }
    }
}

pub(super) fn frame_count(wire: &[u8]) -> usize {
    if wire.len() > WIRE {
        return 0;
    }
    let mut pos = 0usize;
    let mut count = 0usize;
    while pos < wire.len() {
        if next_frame(wire, &mut pos).is_err() {
            return 0;
        }
        count += 1;
    }
    count
}
