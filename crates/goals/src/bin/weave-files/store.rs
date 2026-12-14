//! Artifact files, immutable run identities and generation selection.
use qoredb_goals::{
    canonical::{canonical_json, sha256_hex},
    edge::{self, digest, temporal::Material},
    temporal::Fact,
    weave,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{BufRead, BufReader, Write},
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

pub type R<T> = Result<T, String>;
pub const GEN_SCHEMA: &str = "qoredb-weave/generation/v1";

fn put(path: &Path, bytes: &[u8]) -> R<()> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    File::create_new(path)
        .and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all()))
        .map_err(|e| format!("{}: {e}", path.display()))
}

pub fn read(path: &Path) -> R<Vec<u8>> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn prepare(dir: &Path) -> R<()> {
    fs::create_dir(dir).map_err(|e| e.to_string())
}

pub fn feed_path(dir: &Path, shape: &str, run: usize) -> PathBuf {
    dir.join("feed").join(shape).join(format!("run{run}.bin"))
}
pub fn records_path(dir: &Path, shape: &str, run: usize) -> PathBuf {
    dir.join("runs")
        .join(shape)
        .join(format!("run{run}.records.bin"))
}
pub fn side_path(dir: &Path, shape: &str, run: usize, kind: &str) -> PathBuf {
    dir.join("runs")
        .join(shape)
        .join(format!("run{run}.{kind}"))
}
pub fn directory_path(dir: &Path, shape: &str, layout: &str, kind: &str) -> PathBuf {
    dir.join("dirs")
        .join(shape)
        .join(format!("{layout}.{kind}"))
}

pub fn run_id(plan: &[u8; 32], shape: &str, run: usize) -> [u8; 32] {
    digest(
        b"weave-run",
        &[plan, shape.as_bytes(), &(run as u64).to_le_bytes()],
    )
}

pub fn write_feed(dir: &Path, shape: &str, run: usize, feed: &[u8]) -> R<()> {
    put(&feed_path(dir, shape, run), feed)
}

pub fn write_run(dir: &Path, shape: &str, run: usize, material: &Material, id: &[u8; 32]) -> R<()> {
    put(&records_path(dir, shape, run), &material.records)?;
    put(&side_path(dir, shape, run, "root"), &material.root)?;
    put(&side_path(dir, shape, run, "id"), id)?;
    put(
        &side_path(dir, shape, run, "commitment"),
        &material.commitment,
    )
}

pub fn seal(shape: &str, run: usize, plan: &[u8; 32], feed: &[Fact]) -> R<Material> {
    let id = run_id(plan, shape, run);
    edge::temporal::seal(family(run), "Log", feed, &id)
}

pub fn family(run: usize) -> &'static str {
    ["Clock", "Reverse"][run]
}

pub fn hex32(text: &str) -> R<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return Err("expected a 32-byte digest".into());
    }
    let mut out = [0; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn maps(dir: &Path, generation: u64) -> PathBuf {
    if generation == 1 {
        dir.join("prefix")
    } else {
        dir.to_path_buf()
    }
}

fn known(dir: &Path, generation: u64) -> R<BTreeMap<String, String>> {
    let mut map = BTreeMap::new();
    for shape in weave::SHAPES {
        for run in 0..generation as usize {
            let mut paths = vec![(
                format!("feed/{shape}/run{run}.bin"),
                feed_path(dir, shape, run),
            )];
            for kind in ["records.bin", "root", "id", "commitment"] {
                paths.push((
                    format!("runs/{shape}/run{run}.{kind}"),
                    if kind == "records.bin" {
                        records_path(dir, shape, run)
                    } else {
                        side_path(dir, shape, run, kind)
                    },
                ));
            }
            for (name, path) in paths {
                map.insert(name, sha256_hex(&read(&path)?));
            }
        }
        for layout in weave::LAYOUTS {
            for suffix in ["bytes", "map"] {
                let path = directory_path(&maps(dir, generation), shape, layout, suffix);
                let name = path
                    .strip_prefix(dir)
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .into_owned();
                map.insert(name, sha256_hex(&read(&path)?));
            }
        }
    }
    Ok(map)
}

pub fn write_generation(
    dir: &Path,
    generation: u64,
    plan: &[u8; 32],
    protocol: &[u8; 32],
    cost: &[u8; 32],
    runs: &Value,
    dirs: &Value,
) -> R<[u8; 32]> {
    let files = known(dir, generation)?;
    let value = json!({
        "schema": GEN_SCHEMA,
        "generation": generation,
        "plan_sha256": to_hex(plan),
        "protocol_sha256": to_hex(protocol),
        "cost_sha256": to_hex(cost),
        "runs": runs,
        "directories": dirs,
        "files": files,
    });
    let bytes = canonical_json(&value).map_err(|e| e.to_string())?;
    put(
        &dir.join(format!("generations/{generation}.json")),
        bytes.as_bytes(),
    )?;
    hex32(&sha256_hex(bytes.as_bytes()))
}

pub fn generation_bytes(dir: &Path, generation: u64) -> R<Vec<u8>> {
    read(&dir.join(format!("generations/{generation}.json")))
}

pub fn inventory(dir: &Path, generation: u64) -> R<bool> {
    let bytes = generation_bytes(dir, generation)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok(value["files"] == json!(known(dir, generation)?))
}

pub fn set_current(dir: &Path, generation: u64) -> R<[u8; 32]> {
    if !inventory(dir, generation)? {
        return Err("damaged generation cannot be selected".into());
    }
    let bytes = generation_bytes(dir, generation)?;
    let pin = sha256_hex(&bytes);
    let value = canonical_json(&json!({"generation": generation, "pin": pin}))
        .map_err(|e| e.to_string())?;
    let tmp = dir.join("CURRENT.tmp");
    put(&tmp, value.as_bytes())?;
    fs::rename(&tmp, dir.join("CURRENT")).map_err(|e| e.to_string())?;
    File::open(dir)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    hex32(&pin)
}

pub fn current(dir: &Path) -> R<(u64, String)> {
    let value: Value =
        serde_json::from_slice(&read(&dir.join("CURRENT"))?).map_err(|e| e.to_string())?;
    let generation = value["generation"].as_u64().ok_or("missing generation")?;
    let pin = value["pin"].as_str().ok_or("missing pin")?.to_string();
    Ok((generation, pin))
}

pub struct Manifest {
    pub value: Value,
}

pub fn open_generation(dir: &Path, generation: u64) -> R<Manifest> {
    let (selected, pin) = current(dir)?;
    let bytes = generation_bytes(dir, generation)?;
    if selected != generation || sha256_hex(&bytes) != pin {
        return Err("complete but unselected or stale generation".into());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    if value["schema"] != GEN_SCHEMA || value["generation"].as_u64() != Some(generation) {
        return Err("foreign generation manifest".into());
    }
    if !inventory(dir, generation)? {
        return Err("corrupt generation inventory".into());
    }
    Ok(Manifest { value })
}

pub fn spawn_interrupted_child(dir: &Path) -> R<Value> {
    let staging = dir.join("staging");
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    let mut child = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("--install-child")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("installer stdout")?)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    if line.trim() != "staged" {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("installer did not stage: {line}"));
    }
    child.kill().map_err(|e| e.to_string())?;
    let status = child.wait().map_err(|e| e.to_string())?;
    let partial = read(&staging.join("install.bin"))?;
    if status.signal() != Some(9) || partial.len() != weave::PAGE {
        return Err("child interruption did not leave an incomplete generation".into());
    }
    Ok(json!({
        "schema": "qoredb-weave/interrupt/v1",
        "child_killed": true,"signal":9,"partial_bytes":partial.len(),
        "prefix_sha256": sha256_hex(&partial),
    }))
}

pub fn install_child(dir: &Path) -> R<()> {
    open_generation(dir, 1)?;
    let mut feed = crate::model::Feed { runs: vec![] };
    for run in 0..2 {
        feed.runs.push(crate::model::decode(&read(&feed_path(
            dir,
            "Corrections",
            run,
        ))?)?);
    }
    feed.paths("Corrections")?;
    let table = weave::directory(&crate::directory::paths_of(&feed), "Order")?;
    put(
        &dir.join("staging/install.bin"),
        &table.bytes[..weave::PAGE],
    )?;
    println!("staged");
    std::io::stdout().flush().map_err(|e| e.to_string())?;
    std::io::stdin()
        .read_line(&mut String::new())
        .map_err(|e| e.to_string())?;
    Err("installer unexpectedly resumed".into())
}

pub fn write_interrupt_evidence(dir: &Path, evidence: &Value) -> R<()> {
    let bytes = canonical_json(evidence).map_err(|e| e.to_string())?;
    put(&dir.join("staging/interrupted.json"), bytes.as_bytes())
}

pub fn read_interrupt_evidence(dir: &Path) -> R<Value> {
    serde_json::from_slice(&read(&dir.join("staging/interrupted.json"))?).map_err(|e| e.to_string())
}

pub fn verify_partial(dir: &Path) -> R<bool> {
    let partial = read(&dir.join("staging/install.bin"))?;
    let source = read(&directory_path(dir, "Corrections", "Order", "bytes"))?;
    let proof = read_interrupt_evidence(dir)?;
    Ok(partial.len() == weave::PAGE
        && partial.len() < source.len()
        && source.starts_with(&partial)
        && proof["prefix_sha256"] == sha256_hex(&partial)
        && proof["signal"] == 9)
}
