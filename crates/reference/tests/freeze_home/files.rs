//! Sealed, generated file images. Every seek supplies a checked predecessor
//! proof. The caller never receives the index built by the writer.
use super::{Address, Entry, Rows, Values, bank};
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    os::unix::fs::MetadataExt,
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Binding {
    pub root: bank::Pointer,
    pub size: u64,
    digest: String,
}

#[derive(Default, Serialize, Debug, PartialEq, Eq)]
pub(super) struct Work {
    pub contacts: usize,
    pub proof_and_data_bytes: usize,
    pub max_reply: usize,
    pub records_read: usize,
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

impl Binding {
    pub fn build(path: &Path, rows: Rows) -> Self {
        assert!(!path.exists());
        let mut b = bank::Builder::create(path);
        let mut index = std::collections::BTreeMap::new();
        let mut slot = None;
        let mut current = Values::new();
        for (address, edits) in rows {
            if slot != Some(address.0) {
                current.clear();
                slot = Some(address.0);
            }
            current.extend(edits);
            let ptr = b.body(&serde_json::to_vec(&current).unwrap());
            assert!(index.insert(Address(address.0, address.1), ptr).is_none());
        }
        let root = b.finish(index);
        let bytes = fs::read(path).unwrap();
        Self {
            root,
            size: bytes.len() as u64,
            digest: sha256_hex(&bytes),
        }
    }

    // Readback is separate from a hot lookup. No exposure until the
    // complete target file has been verified and a new lease issued.
    pub fn verify(&self, path: &Path) -> Result<(), String> {
        let raw = fs::read(path).map_err(io)?;
        if raw.len() as u64 != self.size || sha256_hex(&raw) != self.digest {
            return Err("unverified replacement".into());
        }
        Ok(())
    }

    pub fn transfer(&self, from: &Path, to: &Path) -> Result<(), String> {
        if to.exists() {
            return Err("target already in use".into());
        }
        self.verify(from)?;
        fs::copy(from, to).map_err(io)?;
        File::open(to)
            .and_then(|file| file.sync_all())
            .map_err(io)?;
        self.verify(to)
    }

    pub fn open(&self, path: &Path) -> Result<Image, String> {
        let file = File::open(path).map_err(io)?;
        if file.metadata().map_err(io)?.len() != self.size {
            return Err("partial file".into());
        }
        Ok(Image {
            file,
            root: self.root.clone(),
        })
    }
}

pub(super) struct Image {
    file: File,
    root: bank::Pointer,
}

impl Image {
    pub fn identity(&self) -> Result<(u64, u64), String> {
        let meta = self.file.metadata().map_err(io)?;
        Ok((meta.dev(), meta.ino()))
    }

    pub fn read(&self, (slot, at): (u16, u64), work: &mut Work) -> Result<Values, String> {
        let target = Address(slot, at);
        let select = |key: &Address, p: &Entry| {
            if key.0 == target.0 && key <= &target {
                vec![p.clone()]
            } else {
                vec![]
            }
        };
        let wire = bank::answer(&self.file, &self.root, &target, select)?;
        let (_, bodies) = bank::check(&self.root, &target, &wire, select)?;
        work.contacts += 1;
        work.proof_and_data_bytes += wire.len();
        work.max_reply = work.max_reply.max(wire.len());
        work.records_read += bank::frame_count(&wire);
        match bodies.as_slice() {
            [] => Ok(Values::new()),
            [body] => serde_json::from_slice(body).map_err(|e| e.to_string()),
            _ => Err("wrong body count".into()),
        }
    }
}
