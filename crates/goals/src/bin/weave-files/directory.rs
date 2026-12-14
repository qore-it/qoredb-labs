//! Packed per-path routing entries and their file-backed cold reads.
use qoredb_goals::{
    canonical::sha256_hex,
    weave::{self, Directory},
};
use std::{borrow::Cow, fs::File, io::Write, os::unix::fs::FileExt, path::Path};

use crate::store;

pub type R<T> = Result<T, String>;

#[derive(Clone, Copy)]
pub struct Pointer {
    pub bands: u16,
    pub offset: usize,
    pub length: usize,
    resident: usize,
}

pub struct Placed {
    pub bytes: Vec<u8>,
    pub pointers: Vec<u8>,
    pub sizes: Vec<usize>,
    pub pages: Vec<String>,
}

fn decode_pointers(raw: &[u8], layout: usize, runs: usize) -> R<Vec<Pointer>> {
    if raw.len() != 1024 {
        return Err("wrong resident pointer table".into());
    }
    let mut out = Vec::with_capacity(64);
    for (i, p) in raw.as_chunks::<16>().0.iter().enumerate() {
        let key = u32::from_le_bytes(p[..4].try_into().unwrap());
        let branch = p[4];
        let codec = p[5];
        let bands = u16::from_le_bytes(p[6..8].try_into().unwrap());
        let offset = u32::from_le_bytes(p[8..12].try_into().unwrap()) as usize;
        let length = u32::from_le_bytes(p[12..16].try_into().unwrap()) as usize;
        if key as usize != i / 4 + 1
            || branch as usize != i % 4
            || codec as usize != layout
            || bands as usize != runs + usize::from(i % 4 != 0)
            || length == 0
        {
            return Err("foreign routing pointer".into());
        }
        let resident = out.last().map_or(0, |p: &Pointer| p.resident + p.length);
        out.push(Pointer {
            bands,
            offset,
            length,
            resident,
        });
    }
    Ok(out)
}

pub fn validate(
    bytes: &[u8],
    pointers: &[u8],
    sizes: &[usize],
    layout: usize,
    runs: usize,
) -> R<Vec<Pointer>> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(weave::PAGE) {
        return Err("unpadded routing map".into());
    }
    if sizes.len() != weave::PATHS {
        return Err("wrong routing entry count".into());
    }
    let table = decode_pointers(pointers, layout, runs)?;
    for (at, p) in table.iter().enumerate() {
        if p.length != sizes[at]
            || p.offset + p.length > bytes.len()
            || p.offset / weave::PAGE != (p.offset + p.length - 1) / weave::PAGE
        {
            return Err("split or out-of-range routing entry".into());
        }
    }
    for pair in table.windows(2) {
        if pair[0].offset + pair[0].length > pair[1].offset {
            return Err("reordered routing entries".into());
        }
    }
    Ok(table)
}

impl Placed {
    pub fn pages(bytes: &[u8]) -> Vec<String> {
        bytes.chunks(weave::PAGE).map(sha256_hex).collect()
    }
}

pub fn write(dir: &Path, shape: &str, layout: &str, paths: &[Vec<u32>], runs: usize) -> R<Placed> {
    let placed = expect(paths, layout, runs)?;
    let dirs = dir.join("dirs").join(shape);
    std::fs::create_dir_all(&dirs).map_err(|e| e.to_string())?;
    for (suffix, body) in [
        ("bytes", placed.bytes.as_slice()),
        ("map", placed.pointers.as_slice()),
    ] {
        let mut f =
            File::create_new(dirs.join(format!("{layout}.{suffix}"))).map_err(|e| e.to_string())?;
        if runs == 2 && shape == "Corrections" && layout == "Order" && suffix == "bytes" {
            let prefix = store::read(&dir.join("staging/install.bin"))?;
            if prefix.len() != weave::PAGE || !body.starts_with(&prefix) {
                return Err("wrong pending directory prefix".into());
            }
            f.write_all(&prefix)
                .and_then(|_| f.write_all(&body[weave::PAGE..]))
                .map_err(|e| e.to_string())?;
        } else {
            f.write_all(body).map_err(|e| e.to_string())?;
        }
        f.sync_all().map_err(|e| e.to_string())?;
    }
    Ok(placed)
}

pub fn expect(paths: &[Vec<u32>], layout: &str, runs: usize) -> R<Placed> {
    let index = weave::LAYOUTS
        .iter()
        .position(|&l| l == layout)
        .ok_or("unknown layout")?;
    let Directory {
        pointers,
        bytes,
        sizes,
    } = weave::directory(paths, layout)?;
    validate(&bytes, &pointers, &sizes, index, runs)?;
    let pages = Placed::pages(&bytes);
    Ok(Placed {
        bytes,
        pointers,
        sizes,
        pages,
    })
}

pub struct Reader {
    packed: Vec<u8>,
    pub physical: usize,
    pub pointers: Vec<Pointer>,
    pub sizes: Vec<usize>,
    pub pages: Vec<String>,
    file: File,
}

impl Reader {
    pub fn open(dir: &Path, shape: &str, layout: &str, expected: &Placed, runs: usize) -> R<Self> {
        let index = weave::LAYOUTS
            .iter()
            .position(|&l| l == layout)
            .ok_or("unknown layout")?;
        let bytes = store::read(&store::directory_path(dir, shape, layout, "bytes"))?;
        let pointers = store::read(&store::directory_path(dir, shape, layout, "map"))?;
        let mut sizes = vec![];
        let table = decode_pointers(&pointers, index, runs)?;
        for p in &table {
            sizes.push(p.length);
        }
        validate(&bytes, &pointers, &sizes, index, runs)?;
        let pages = Placed::pages(&bytes);
        if pages != expected.pages || bytes != expected.bytes || pointers != expected.pointers {
            return Err("directory page coverage changed".into());
        }
        let file = File::open(store::directory_path(dir, shape, layout, "bytes"))
            .map_err(|e| e.to_string())?;
        if file.metadata().map_err(|e| e.to_string())?.len() != bytes.len() as u64 {
            return Err("directory file length changed".into());
        }
        let mut packed = vec![];
        for p in &table {
            packed.extend_from_slice(&bytes[p.offset..p.offset + p.length]);
        }
        Ok(Self {
            packed,
            physical: bytes.len(),
            pointers: table,
            sizes,
            pages,
            file,
        })
    }

    pub fn entry(&self, index: usize, cold: bool) -> R<Cow<'_, [u8]>> {
        let p = self.pointers.get(index).ok_or("missing routing entry")?;
        if !cold {
            return Ok(Cow::Borrowed(
                &self.packed[p.resident..p.resident + p.length],
            ));
        }
        let page = p.offset / weave::PAGE;
        let mut raw = vec![0; weave::PAGE];
        self.file
            .read_exact_at(&mut raw, (page * weave::PAGE) as u64)
            .map_err(|_| "short directory page")?;
        if sha256_hex(&raw) != self.pages[page] {
            return Err("unauthenticated directory page".into());
        }
        let at = p.offset % weave::PAGE;
        Ok(Cow::Owned(raw[at..at + p.length].to_vec()))
    }
}

pub fn paths_of(feed: &crate::model::Feed) -> Vec<Vec<u32>> {
    let mut out = Vec::with_capacity(weave::PATHS);
    for key in 0..crate::model::KEYS {
        for branch in 0..crate::model::BRANCHES {
            out.push(feed.path(key, branch).into_iter().map(|e| e.time).collect());
        }
    }
    out
}
