//! Actual six-level ordered run, including a re-guarded path substitution.
use qoredb_goals::{
    canonical::sha256_hex,
    edge::{
        self, Grant, PAGES, VIEWS,
        canopy::{self, DEPTH, STARS, WIDTH},
    },
};
use serde_json::{Value, json};
use std::{
    env,
    error::Error,
    fs::{self, File},
    io::Write,
    os::unix::fs::FileExt,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PLAN: &[u8] = include_bytes!("../../../../docs/research/edge-canopy.md");

fn put(path: &Path, data: &[u8]) -> Result<()> {
    let mut out = File::create_new(path)?;
    out.write_all(data)?;
    out.sync_all()?;
    Ok(())
}

fn different_root(index: &[u8], record: &[u8]) -> Result<()> {
    let g = canopy::grant(0, 1);
    let mut old = index.to_vec();
    old[63] ^= 1;
    if canopy::read(&old, 0, 0, g, g, record).is_ok()
        || canopy::read(index, 0, 0, g, g, &record[..WIDTH - 1]).is_ok()
    {
        return Err("changed root or length accepted".into());
    }
    Ok(())
}

fn experiment(path: &Path, create: bool) -> Result<Value> {
    let (expected, bytes) = canopy::seal()?;
    let catalog = path.join("catalog.bin");
    let records = path.join("records.bin");
    if create {
        fs::create_dir(path)?;
        put(&records, &bytes)?;
        put(&catalog, &expected)?;
        File::open(path)?.sync_all()?;
    }
    let index = fs::read(catalog)?;
    let file = File::open(&records)?;
    if expected != index.as_slice()
        || file.metadata()?.len() != bytes.len() as u64
        || fs::read_dir(path)?.count() != 2
    {
        return Err("changed canopy or length".into());
    }
    let mut queries = 0;
    let mut rejected = 0;
    let mut distinct = std::collections::BTreeSet::new();
    for i in 0..STARS {
        let family = canopy::family(i)?;
        if !distinct.insert(sha256_hex(&family.bodies[0])) {
            return Err("repeated star".into());
        }
        for v in 0..VIEWS {
            let g = canopy::grant(i, v);
            for page in 0..PAGES {
                let offset = (i * PAGES + page) * WIDTH;
                let mut record = [0; WIDTH];
                file.read_exact_at(&mut record, offset as u64)?;
                if canopy::read(&index, i, page, g, g, &record)? != family.page(v, page)
                    || record != bytes[offset..offset + WIDTH]
                {
                    return Err("wrong published window".into());
                }
                if queries == 0 {
                    different_root(&index, &record)?;
                    rejected += 2;
                }
                if canopy::read(&index, i, page, g, Grant { revoked: true, ..g }, &record).is_ok() {
                    return Err("withdrawn selection".into());
                }
                let other = i ^ 1;
                let other_g = canopy::grant(other, v);
                let head = edge::guard(other * PAGES + page, &record[64..]);
                record[..64].copy_from_slice(&head);
                if canopy::read(&index, other, page, other_g, other_g, &record).is_ok() {
                    return Err("substituted ordinal".into());
                }
                let next = ((i ^ 2) * PAGES + page + 1) * WIDTH;
                record[WIDTH - 64..].copy_from_slice(&bytes[next - 64..next]);
                record[WIDTH - 32 * DEPTH..WIDTH - 32 * (DEPTH - 1)]
                    .copy_from_slice(&bytes[next - 32 * DEPTH..next - 32 * (DEPTH - 1)]);
                let head = edge::guard(i * PAGES + page, &record[64..]);
                record[..64].copy_from_slice(&head);
                if canopy::read(&index, i, page, g, g, &record).is_ok() {
                    return Err("sibling substitution".into());
                }
                rejected += 3;
                queries += 1;
            }
        }
    }
    Ok(
        json!({"schema":"qoredb-edge/run/v1","extension_sha256":sha256_hex(PLAN),
        "qualification_evidence":false,"depth":DEPTH,"stars":distinct.len(),"width":WIDTH,
        "catalog_bytes":index.len(),"catalog_sha256":sha256_hex(&index),"file_bytes":bytes.len(),
        "file_sha256":sha256_hex(&bytes),"queries":queries,"read_bytes":queries*WIDTH,"rejected":rejected}),
    )
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [cmd, data, dir] = args.as_slice() else {
        return Err("usage: edge-canopy build|verify DATA DIR".into());
    };
    if cmd != "build" && cmd != "verify" {
        return Err("unknown operation".into());
    }
    for name in ["direct.out", "direct-price.out", "joint.out"] {
        let h = sha256_hex(&fs::read(Path::new(data).join(name))?);
        if !std::str::from_utf8(PLAN)?.contains(&h) {
            return Err("unbound canopy input".into());
        }
    }
    let report = experiment(Path::new(dir), cmd == "build")?;
    if cmd == "verify"
        && fs::read(Path::new(data).join("canopy.out"))? != format!("{report}\n").as_bytes()
    {
        return Err("canopy transcript not reproduced".into());
    }
    println!("{report}");
    Ok(())
}
