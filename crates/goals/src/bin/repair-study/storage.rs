use super::{COUNT, Cell, EXTENT, Result, hex};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::Path,
};

pub type Part = (usize, usize, Vec<u8>);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub cell: Cell,
    pub canonical: Vec<String>,
    pub packets: [Vec<Vec<String>>; 4],
    pub width: usize,
    pub size: usize,
}

#[derive(Default, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub masks: [u8; 4],
    pub remote: [usize; 4],
    pub local: usize,
    pub written: usize,
    pub digest: String,
}

pub fn put(path: &Path, data: &[u8]) -> Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}

pub fn sync(dir: &Path) -> Result<()> {
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub fn seed(dir: &Path, cell: Cell, cold: &[Vec<u8>]) -> Result<Manifest> {
    if cold.len() != COUNT {
        return Err("missing extents".into());
    }
    fs::create_dir(dir)?;
    let mut zones = [const { Vec::new() }; 4];
    let mut packets = [const { Vec::new() }; 4];
    let mut spare = Vec::new();
    let mut canonical = Vec::new();
    for (i, bytes) in cold.iter().enumerate() {
        if bytes.len() != EXTENT {
            return Err("bad extent length".into());
        }
        canonical.push(hex(bytes));
        if cell.reuse && i.is_multiple_of(2) {
            spare.extend_from_slice(bytes);
        }
        for (zone, symbols) in cell.layout.encode(bytes)?.iter().enumerate() {
            packets[zone].push(symbols.iter().map(|v| hex(v)).collect::<Vec<_>>());
            for symbol in symbols {
                zones[zone].extend_from_slice(symbol);
            }
        }
    }
    let width = packets[0][0].len();
    let size = zones[0].len() / (COUNT * width);
    for (zone, data) in zones.iter().enumerate() {
        if data.len() != COUNT * size * width {
            return Err("unbalanced placement".into());
        }
        put(&dir.join(format!("zone-{zone}")), data)?;
    }
    if cell.reuse {
        put(&dir.join("spare"), &spare)?;
    }
    let m = Manifest {
        cell,
        canonical,
        packets,
        width,
        size,
    };
    put(&dir.join("manifest"), &serde_json::to_vec(&m)?)?;
    sync(dir)?;
    fs::remove_file(dir.join(format!("zone-{}", cell.lost)))?;
    if let Some(z) = cell.omit() {
        fs::remove_file(dir.join(format!("zone-{z}")))?;
    }
    sync(dir)?;
    Ok(m)
}

fn fetch(path: &Path, pos: usize, len: usize, digest: &str) -> Result<Vec<u8>> {
    let mut data = vec![0; len];
    File::open(path)?.read_exact_at(&mut data, (pos * len) as u64)?;
    if hex(&data) != digest {
        return Err("packet or spare commitment mismatch".into());
    }
    Ok(data)
}

impl Manifest {
    pub fn open(dir: &Path, expected: &str) -> Result<Self> {
        let raw = fs::read(dir.join("manifest"))?;
        if hex(&raw) != expected {
            return Err("untrusted manifest".into());
        }
        let m: Self = serde_json::from_slice(&raw)?;
        if m.cell.lost >= 4
            || m.cell.slow >= 4
            || m.cell.slow == m.cell.lost
            || m.width != m.cell.layout.zone_packets()
            || m.size != EXTENT / m.cell.layout.data_packets()
            || m.canonical.len() != COUNT
            || m.packets
                .iter()
                .any(|z| z.len() != COUNT || z.iter().any(|v| v.len() != m.width))
        {
            return Err("invalid placement manifest".into());
        }
        for z in 0..4 {
            let excluded = z == m.cell.lost || Some(z) == m.cell.omit();
            if dir.join(format!("zone-{z}")).try_exists()? == excluded {
                return Err("unexpected surviving zone set".into());
            }
        }
        Ok(m)
    }

    pub fn read(&self, dir: &Path, i: usize, z: usize, p: usize) -> Result<Part> {
        let (path, k) = if self.cell.lost == z {
            (dir.join(format!("extent-{i}")), p)
        } else {
            (dir.join(format!("zone-{z}")), i * self.width + p)
        };
        let data = fetch(&path, k, self.size, &self.packets[z][i][p])?;
        Ok((z, p, data))
    }

    pub fn full(&self, dir: &Path, zones: [usize; 2]) -> Result<Vec<Vec<u8>>> {
        let mut cold = vec![];
        for i in 0..COUNT {
            let mut inputs = vec![];
            for z in zones {
                for p in 0..self.width {
                    inputs.push(self.read(dir, i, z, p)?);
                }
            }
            let data = self.cell.layout.decode(&inputs)?;
            if hex(&data) != self.canonical[i] {
                return Err("wrong canonical extent".into());
            }
            cold.push(data);
        }
        Ok(cold)
    }

    fn remote(&self, dir: &Path, i: usize, w: &mut Work) -> Result<Vec<Vec<u8>>> {
        let c = self.cell;
        let mut inputs = vec![];
        let rotation = if c.reuse { i / 2 } else { i };
        for (z, p) in c.layout.recipe(c.lost, c.omit(), rotation)? {
            if z >= 4
                || z == c.lost
                || Some(z) == c.omit()
                || p >= self.width
                || w.masks[z] & (1 << p) != 0
            {
                return Err("ineligible or duplicate transfer".into());
            }
            inputs.push(self.read(dir, i, z, p)?);
            w.remote[z] += self.size;
            w.masks[z] |= 1 << p;
        }
        Ok(c.layout.repair(c.lost, &inputs)?)
    }

    pub fn build(&self, dir: &Path, i: usize) -> Result<(Work, Vec<u8>)> {
        let mut w = Work::default();
        let c = self.cell;
        let parts = if c.reuse && i.is_multiple_of(2) {
            let bytes = fetch(&dir.join("spare"), i / 2, EXTENT, &self.canonical[i])?;
            w.local = bytes.len();
            std::mem::take(&mut c.layout.encode(&bytes)?[c.lost])
        } else {
            self.remote(dir, i, &mut w)?
        };
        let bytes = parts.concat();
        self.check(i, &bytes)?;
        w.written = bytes.len();
        w.digest = hex(&bytes);
        Ok((w, bytes))
    }

    pub fn check(&self, i: usize, bytes: &[u8]) -> Result<()> {
        if bytes.len() != self.width * self.size
            || bytes
                .chunks_exact(self.size)
                .enumerate()
                .any(|(p, b)| hex(b) != self.packets[self.cell.lost][i][p])
        {
            return Err("incomplete or corrupt replacement".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Layout;

    fn seeded(dir: &Path) -> Manifest {
        let c = Cell {
            layout: Layout::Pair,
            lost: 2,
            slow: 1,
            absent: true,
            reuse: true,
        };
        let data = (0..COUNT)
            .map(|i| vec![i as u8; EXTENT])
            .collect::<Vec<_>>();
        seed(dir, c, &data).unwrap()
    }

    #[test]
    fn enforced_loss_and_placement_shape() {
        let temp = tempfile::tempdir().unwrap();
        let dir = &temp.path().join("cold");
        let mut m = seeded(dir);
        let digest = hex(&serde_json::to_vec(&m).unwrap());
        assert!(Manifest::open(dir, &digest).is_ok());
        assert!(!dir.join("zone-1").exists());
        assert!(!dir.join("zone-2").exists());
        fs::copy(dir.join("zone-0"), dir.join("zone-1")).unwrap();
        assert!(Manifest::open(dir, &digest).is_err());
        fs::remove_file(dir.join("zone-1")).unwrap();
        m.packets[3].pop();
        let malformed = serde_json::to_vec(&m).unwrap();
        fs::write(dir.join("manifest"), &malformed).unwrap();
        assert!(Manifest::open(dir, &hex(&malformed)).is_err());
    }

    #[test]
    fn helpers_and_spare_are_bound_to_the_requested_position() {
        let temp = tempfile::tempdir().unwrap();
        let dir = &temp.path().join("cold");
        let m = seeded(dir);
        let (local, _) = m.build(dir, 0).unwrap();
        assert_eq!(local.local, EXTENT);
        let (remote, _) = m.build(dir, 1).unwrap();
        assert_eq!(remote.remote, [EXTENT / 2, 0, 0, EXTENT / 2]);
        for name in ["zone-0", "spare"] {
            let path = dir.join(name);
            let mut bytes = fs::read(&path).unwrap();
            let n = if name == "zone-0" { m.size } else { EXTENT };
            bytes.rotate_left(n);
            fs::write(&path, bytes).unwrap();
        }
        assert!(m.build(dir, 0).is_err());
        assert!(m.build(dir, 1).is_err());
    }
}
