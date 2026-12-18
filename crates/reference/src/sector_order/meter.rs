//! Block-layer and per-thread I/O instrumentation for direct reads.

use std::collections::BTreeSet;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use qoredb_goals::order::sector::{Count, Counters, Device, Layer};

use crate::Result;

const MAX_LAYERS: usize = 32;

pub(super) struct Meter {
    device: Device,
    layers: Vec<LayerRef>,
    root: PathBuf,
    io: PathBuf,
}

struct LayerRef {
    path: PathBuf,
    id: (u32, u32),
    geometry: (u64, u64, u64),
}

impl Meter {
    pub(super) fn discover(dir: &Path) -> Result<Self> {
        Self::discover_with(dir, Path::new("/sys"), Path::new("/proc/thread-self/io"))
    }

    pub(super) fn device(&self) -> Device {
        self.device.clone()
    }

    pub(super) fn snapshot(&self) -> Result<Counters> {
        let (task_bytes, task_syscr) = read_thread_io(&self.io)?;
        let mut layers = Vec::with_capacity(self.layers.len());
        for (index, layer) in self.layers.iter().enumerate() {
            self.verify(index)?;
            let text = read_text(&layer.path.join("stat"), "block stat")?;
            let (requests, sectors) = parse_stat(&text)?;
            layers.push(Count { requests, sectors });
        }
        Ok(Counters {
            task_bytes,
            task_syscr,
            layers,
        })
    }

    fn discover_with(dir: &Path, sysfs: &Path, io: &Path) -> Result<Self> {
        let meta = fs::metadata(dir).map_err(|err| format!("experiment dir: {err}"))?;
        if !meta.is_dir() {
            return Err("experiment path is not a directory".into());
        }
        Self::for_device(meta.dev(), sysfs, io)
    }

    fn for_device(dev: u64, sysfs: &Path, io: &Path) -> Result<Self> {
        let root = canonical_root(sysfs)?;
        let mut ids = BTreeSet::new();
        let mut paths = BTreeSet::new();
        let mut device_layers = Vec::new();
        let mut layers = Vec::new();
        let mut current = (rustix::fs::major(dev), rustix::fs::minor(dev));
        loop {
            if layers.len() >= MAX_LAYERS {
                return Err("too many block device layers".into());
            }
            if !ids.insert(current) {
                return Err("block device loop".into());
            }
            let path = resolve_device(&root, current)?;
            if !paths.insert(path.clone()) {
                return Err("block device alias".into());
            }
            let geometry = read_geometry(&path)?;
            let text = read_text(&path.join("stat"), "block stat")?;
            parse_stat(&text)?;
            device_layers.push(Layer {
                major: current.0,
                minor: current.1,
                logical: geometry.0,
                physical: geometry.1,
                minimum: geometry.2,
            });
            layers.push(LayerRef {
                path: path.clone(),
                id: current,
                geometry,
            });
            let Some(slave) = backing(&path)? else {
                break;
            };
            if !slave.starts_with(&root) {
                return Err("backing device escapes sysfs".into());
            }
            require_dir(&slave, "backing device")?;
            let next = read_dev_id(&slave.join("dev"))?;
            if resolve_device(&root, next)? != slave {
                return Err("backing device alias".into());
            }
            current = next;
        }
        Ok(Self {
            device: Device {
                layers: device_layers,
            },
            layers,
            root,
            io: io.to_path_buf(),
        })
    }

    fn verify(&self, index: usize) -> Result<()> {
        let layer = &self.layers[index];
        let path = resolve_device(&self.root, layer.id)?;
        if path != layer.path {
            return Err("block device identity changed".into());
        }
        if read_geometry(&path)? != layer.geometry {
            return Err("block device geometry changed".into());
        }
        match backing(&path)? {
            None => {
                if index + 1 != self.layers.len() {
                    return Err("block linkage changed".into());
                }
            }
            Some(slave) => {
                let next = self
                    .layers
                    .get(index + 1)
                    .ok_or("unexpected block backing")?;
                if slave != next.path {
                    return Err("block linkage changed".into());
                }
                if read_dev_id(&slave.join("dev"))? != next.id {
                    return Err("backing device identity changed".into());
                }
            }
        }
        Ok(())
    }
}

fn canonical_root(sysfs: &Path) -> Result<PathBuf> {
    let root = fs::canonicalize(sysfs).map_err(|err| format!("sysfs: {err}"))?;
    require_dir(&root, "sysfs root")?;
    Ok(root)
}

fn resolve_device(root: &Path, id: (u32, u32)) -> Result<PathBuf> {
    let link = root.join("dev/block").join(format!("{}:{}", id.0, id.1));
    let path =
        fs::canonicalize(&link).map_err(|err| format!("block device {}:{}: {err}", id.0, id.1))?;
    if !path.starts_with(root) {
        return Err("block device escapes sysfs".into());
    }
    require_dir(&path, "block device")?;
    if read_dev_id(&path.join("dev"))? != id {
        return Err("block device identity mismatch".into());
    }
    Ok(path)
}

fn backing(path: &Path) -> Result<Option<PathBuf>> {
    let slaves = path.join("slaves");
    let meta = match fs::symlink_metadata(&slaves) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("slaves: {err}")),
    };
    if !meta.is_dir() {
        return Err("slaves is not a directory".into());
    }
    let mut entries = fs::read_dir(&slaves).map_err(|err| format!("slaves: {err}"))?;
    let Some(first) = entries.next() else {
        return Ok(None);
    };
    let entry = first.map_err(|err| format!("slave entry: {err}"))?;
    if entries.next().is_some() {
        return Err("unsupported block fanout".into());
    }
    let target = fs::canonicalize(entry.path()).map_err(|err| format!("slave link: {err}"))?;
    Ok(Some(target))
}

fn queue_dir(path: &Path) -> Result<PathBuf> {
    let own = path.join("queue");
    match fs::symlink_metadata(&own) {
        Ok(meta) if meta.is_dir() => return Ok(own),
        Ok(_) => return Err("queue is not a directory".into()),
        Err(err) if err.kind() != ErrorKind::NotFound => return Err(format!("queue: {err}")),
        Err(_) => {}
    }
    let partition = path.join("partition");
    match fs::symlink_metadata(&partition) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => return Err("partition marker is not a file".into()),
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Err("missing queue and not a partition".into());
        }
        Err(err) => return Err(format!("partition: {err}")),
    }
    let parent = path.parent().ok_or("partition has no parent disk")?;
    let queue = parent.join("queue");
    match fs::symlink_metadata(&queue) {
        Ok(meta) if meta.is_dir() => {}
        _ => return Err("partition missing parent queue".into()),
    }
    match fs::symlink_metadata(parent.join("dev")) {
        Ok(meta) if meta.is_file() => {}
        _ => return Err("partition parent is not a block device".into()),
    }
    Ok(queue)
}

fn read_geometry(path: &Path) -> Result<(u64, u64, u64)> {
    let queue = queue_dir(path)?;
    let logical = read_size(&queue.join("logical_block_size"), "logical_block_size")?;
    let physical = read_size(&queue.join("physical_block_size"), "physical_block_size")?;
    let minimum = read_size(&queue.join("minimum_io_size"), "minimum_io_size")?;
    if logical == 0 || physical == 0 || minimum == 0 {
        return Err("zero block size".into());
    }
    Ok((logical, physical, minimum))
}

fn read_size(path: &Path, what: &str) -> Result<u64> {
    let text = read_text(path, what)?;
    decimal_u64(&text, what)
}

fn read_dev_id(path: &Path) -> Result<(u32, u32)> {
    let text = read_text(path, "block device id")?;
    parse_dev_id(&text)
}

fn read_thread_io(path: &Path) -> Result<(u64, u64)> {
    let text = read_text(path, "thread io")?;
    parse_thread_io(&text)
}

fn read_text(path: &Path, what: &str) -> Result<String> {
    fs::read_to_string(path).map_err(|err| format!("{what}: {err}"))
}

fn require_dir(path: &Path, what: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(format!("{what} is not a directory")),
        Err(err) => Err(format!("{what}: {err}")),
    }
}

fn parse_dev_id(text: &str) -> Result<(u32, u32)> {
    let (major, minor) = text
        .trim()
        .split_once(':')
        .ok_or("invalid block device id")?;
    let major =
        u32::try_from(decimal_u64(major, "device major")?).map_err(|_| "invalid device major")?;
    let minor =
        u32::try_from(decimal_u64(minor, "device minor")?).map_err(|_| "invalid device minor")?;
    Ok((major, minor))
}

fn parse_stat(text: &str) -> Result<(u64, u64)> {
    let values = text
        .split_ascii_whitespace()
        .map(|field| decimal_u64(field, "block stat field"))
        .collect::<Result<Vec<_>>>()?;
    if values.len() < 3 {
        return Err("short block stat".into());
    }
    Ok((values[0], values[2]))
}

fn parse_thread_io(text: &str) -> Result<(u64, u64)> {
    let mut read_bytes = None;
    let mut syscr = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':').ok_or("malformed thread io line")?;
        let value = decimal_u64(value, "thread io value")?;
        let field = match key.trim() {
            "read_bytes" => &mut read_bytes,
            "syscr" => &mut syscr,
            _ => continue,
        };
        if field.replace(value).is_some() {
            return Err(format!("duplicate thread io {key}"));
        }
    }
    Ok((
        read_bytes.ok_or("missing thread io read_bytes")?,
        syscr.ok_or("missing thread io syscr")?,
    ))
}

fn decimal_u64(text: &str, what: &str) -> Result<u64> {
    let text = text.trim();
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid {what}"));
    }
    text.parse::<u64>().map_err(|_| format!("invalid {what}"))
}

#[cfg(test)]
mod tests;
