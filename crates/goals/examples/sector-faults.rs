//! Negative controls on a disposable sector trial copy.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Trial<'a> {
    checker: &'a str,
    dir: &'a Path,
    flags: BTreeMap<&'a str, &'a str>,
}

impl Trial<'_> {
    fn run(&self, raw: &[u8]) -> Result<Output> {
        fs::write(self.dir.join("report.json"), raw)?;
        let mut cmd = Command::new(self.checker);
        cmd.args(["verify-sector", "--json", "--work"])
            .arg(self.dir)
            .args(["--sha256", &sha256_hex(raw)]);
        for (key, arg) in &self.flags {
            cmd.args([*key, *arg]);
        }
        Ok(cmd.output()?)
    }

    fn reject_raw(&self, raw: &[u8], name: &str, why: &str) -> Result<Value> {
        let out = self.run(raw)?;
        let error = String::from_utf8(out.stderr)?;
        if out.status.code() != Some(1)
            || !out.stdout.is_empty()
            || !error.contains(why)
            || error.contains("panicked")
        {
            return Err(format!("wrong rejection for {name}: {} {error}", out.status).into());
        }
        Ok(json!({"case":name,"reason":error.trim()}))
    }

    fn reject(&self, report: &Value, name: &str, why: &str) -> Result<Value> {
        self.reject_raw(&serde_json::to_vec(report)?, name, why)
    }
}

fn copy(input: &Path, out: &Path, depth: u8) -> Result<()> {
    if depth > 4 || !input.symlink_metadata()?.is_dir() {
        return Err("invalid evidence tree".into());
    }
    fs::create_dir(out)?;
    for entry in fs::read_dir(input)? {
        let entry = entry?;
        let path = entry.path();
        let target = out.join(entry.file_name());
        let info = path.symlink_metadata()?;
        if info.is_dir() {
            copy(&path, &target, depth + 1)?;
        } else if info.is_file() && info.len() <= 256 << 20 {
            fs::copy(&path, target)?;
        } else {
            return Err("redirected or oversized sector file".into());
        }
    }
    Ok(())
}

fn change(report: &Value, path: &str, new: Value) -> Result<Value> {
    let mut edited = report.clone();
    let field = edited
        .pointer_mut(path)
        .ok_or_else(|| format!("missing {path}"))?;
    if field == &new {
        return Err(format!("ineffective fault at {path}").into());
    }
    *field = new;
    Ok(edited)
}

fn bump(report: &Value, path: &str, delta: i64) -> Result<Value> {
    let mut edited = report.clone();
    let field = edited
        .pointer_mut(path)
        .ok_or_else(|| format!("missing {path}"))?;
    let old = field
        .as_u64()
        .ok_or_else(|| format!("expected unsigned at {path}"))?;
    let new = if delta >= 0 {
        old + delta as u64
    } else {
        old.checked_sub(delta.unsigned_abs())
            .ok_or_else(|| format!("underflow at {path}"))?
    };
    if new == old {
        return Err(format!("ineffective fault at {path}").into());
    }
    *field = json!(new);
    Ok(edited)
}

fn copy_field(report: &Value, from: &str, to: &str) -> Result<Value> {
    let mut edited = report.clone();
    let source = report
        .pointer(from)
        .ok_or_else(|| format!("missing {from}"))?
        .clone();
    let target = edited
        .pointer_mut(to)
        .ok_or_else(|| format!("missing {to}"))?;
    if *target == source {
        return Err(format!("ineffective fault at {to}").into());
    }
    *target = source;
    Ok(edited)
}

fn fields(t: &Trial<'_>, r: &Value) -> Result<Vec<Value>> {
    let mut cases = vec![];
    cases.push(t.reject(
        &change(r, "/profile", json!("other"))?,
        "profile",
        "wrong sector experiment",
    )?);
    cases.push(t.reject(
        &change(r, "/device/layers/0/logical", json!(4096))?,
        "device geometry",
        "sector device",
    )?);
    let mut alias = r.clone();
    let layers = alias["device"]["layers"]
        .as_array_mut()
        .ok_or("missing layers")?;
    layers.push(layers.first().ok_or("empty device")?.clone());
    cases.push(t.reject(&alias, "device alias", "sector device")?);
    let mut sparse = r.clone();
    let arms = sparse
        .pointer_mut("/arms")
        .and_then(Value::as_array_mut)
        .ok_or("missing arms")?;
    let count = arms.len();
    arms.retain(|arm| arm["shape"].as_str() != Some("Reply"));
    if arms.len() == count {
        return Err("ineffective missing shape".into());
    }
    cases.push(t.reject(&sparse, "missing shapes", "sector schedule")?);
    cases.push(t.reject(
        &change(r, "/arms/0/k", json!(3))?,
        "arm k",
        "sector schedule",
    )?);
    cases.push(t.reject(
        &change(r, "/arms/0/acquisitions/1/missing", json!(1))?,
        "switched mask",
        "sector schedule",
    )?);
    cases.push(t.reject(
        &change(r, "/arms/0/acquisitions/0/passes/0/probe", json!("Repeat"))?,
        "pass order",
        "sector schedule",
    )?);
    cases.push(t.reject(
        &change(r, "/arms/0/root_sha256", json!("0".repeat(64)))?,
        "root pin",
        "sector root",
    )?);
    cases.push(t.reject(
        &change(r, "/arms/0/acquisitions/0/offset", json!(500))?,
        "acquisition alignment",
        "sector acquisition",
    )?);
    cases.push(t.reject(
        &change(r, "/arms/0/acquisitions/0/elapsed_ns", json!(0))?,
        "acquisition clock",
        "sector acquisition",
    )?);
    cases.push(t.reject(
        &change(
            r,
            "/arms/0/acquisitions/0/source_sha256",
            json!("0".repeat(64)),
        )?,
        "stale source",
        "sector acquisition",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/0/passes/0/requests", -1)?,
        "answer requests",
        "sector answers",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/0/passes/0/hits", -1)?,
        "answer hits",
        "sector answers",
    )?);
    cases.push(t.reject(
        &change(
            r,
            "/arms/0/acquisitions/0/passes/0/answers_sha256",
            json!("0".repeat(64)),
        )?,
        "answer digest",
        "sector answers",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/0/passes/0/bill/data/0", 1)?,
        "bill data",
        "sector bill",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/0/passes/0/bill/routes", 1)?,
        "bill route",
        "sector bill",
    )?);
    cases.push(t.reject(
        &bump(
            r,
            "/arms/0/acquisitions/0/passes/0/bill/credited_sectors",
            1,
        )?,
        "bill credit",
        "sector bill",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/1/passes/0/bill/missing_bytes", 1)?,
        "audit debt",
        "sector bill",
    )?);
    cases.push(t.reject(
        &bump(r, "/arms/0/acquisitions/0/passes/0/bill/scrub_bytes", 1)?,
        "bill scrub",
        "sector bill",
    )?);
    cases.push(t.reject(
        &change(
            r,
            "/arms/0/acquisitions/0/passes/0/scrub_ns",
            json!(u64::MAX),
        )?,
        "sweep timing",
        "sector timing",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/arms/0/acquisitions/0/passes/0/before/task_bytes",
            "/arms/0/acquisitions/0/passes/1/before/task_bytes",
        )?,
        "counter reset",
        "sector counter",
    )?);
    let mut layers = r
        .pointer("/arms/0/acquisitions/0/passes/0/finished/layers")
        .and_then(Value::as_array)
        .ok_or("missing counter layers")?
        .clone();
    layers.pop().ok_or("missing counter layer")?;
    cases.push(t.reject(
        &change(
            r,
            "/arms/0/acquisitions/0/passes/0/finished/layers",
            json!(layers),
        )?,
        "missing counter layer",
        "sector counter",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/arms/0/acquisitions/0/passes/0/before/task_bytes",
            "/arms/0/acquisitions/0/passes/0/after/task_bytes",
        )?,
        "caller drop",
        "sector counter",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/arms/0/acquisitions/0/passes/0/before/task_syscr",
            "/arms/0/acquisitions/0/passes/0/after/task_syscr",
        )?,
        "submitted drop",
        "sector counter",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/arms/0/acquisitions/0/passes/0/before/layers/0/sectors",
            "/arms/0/acquisitions/0/passes/0/after/layers/0/sectors",
        )?,
        "volume drop",
        "sector counter",
    )?);
    Ok(cases)
}

fn physical(t: &Trial<'_>, raw: &[u8]) -> Result<Vec<Value>> {
    let root = t.dir.join("Open-2");
    let mut cases = vec![];
    for (name, at) in [("0.pack", 0usize), ("0.root", 8)] {
        let path = root.join(name);
        let old = fs::read(&path)?;
        if at >= old.len() {
            return Err(format!("short {name}").into());
        }
        let mut changed = old.clone();
        changed[at] ^= 1;
        fs::write(&path, &changed)?;
        let result = t.reject_raw(raw, name, "evidence digest changed");
        fs::write(&path, &old)?;
        cases.push(result?);
    }
    let keys = root.join("0.keys");
    let old = fs::read(&keys)?;
    if old.len() <= 1 {
        return Err("short keys".into());
    }
    fs::write(&keys, &old[..old.len() / 2])?;
    let result = t.reject_raw(raw, "keys truncation", "evidence digest changed");
    fs::write(&keys, &old)?;
    cases.push(result?);
    let first = root.join("0.pack");
    let second = root.join("1.pack");
    let (a, b) = (fs::read(&first)?, fs::read(&second)?);
    fs::write(&first, &b)?;
    fs::write(&second, &a)?;
    let result = t.reject_raw(raw, "pack swap", "evidence digest changed");
    fs::write(&first, &a)?;
    fs::write(&second, &b)?;
    cases.push(result?);
    let alias = root.join("2.root");
    let old = fs::read(&alias)?;
    fs::remove_file(&alias)?;
    symlink("0.root", &alias)?;
    let result = t.reject_raw(raw, "symlink alias", "aliased sector file");
    fs::remove_file(&alias)?;
    fs::write(&alias, &old)?;
    cases.push(result?);
    Ok(cases)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).filter(|s| s != "--json").collect();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-sector FLAGS".into());
    };
    if command != "verify-sector" || !rest.len().is_multiple_of(2) {
        return Err("wrong verification arguments".into());
    }
    let mut flags = BTreeMap::new();
    for [key, arg] in rest.as_chunks::<2>().0 {
        if flags.insert(key.as_str(), arg.as_str()).is_some() {
            return Err("duplicate argument".into());
        }
    }
    let work = Path::new(flags.remove("--work").ok_or("missing work")?);
    let pin = flags.remove("--sha256").ok_or("missing sha256")?;
    let raw = fs::read(work.join("report.json"))?;
    if sha256_hex(&raw) != pin {
        return Err("wrong evidence pin".into());
    }
    let scan = Path::new(*flags.get("--scan").ok_or("missing scan")?);
    let scan_pin = *flags.get("--scan-sha256").ok_or("missing scan pin")?;
    let src = fs::read(scan.join("report.json"))?;
    if sha256_hex(&src) != scan_pin {
        return Err("wrong scan evidence pin".into());
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("sector");
    copy(work, &dir, 0)?;
    let trial = Trial {
        checker,
        dir: &dir,
        flags,
    };
    let before = trial.run(&raw)?;
    if !before.status.success() {
        return Err(String::from_utf8(before.stderr)?.into());
    }
    let receipt: Value = serde_json::from_slice(&before.stdout)?;
    if receipt["verified"] != true || receipt["report_sha256"] != pin {
        return Err("missing baseline verification".into());
    }
    let report: Value = serde_json::from_slice(&raw)?;
    let fields = fields(&trial, &report)?;
    let files = physical(&trial, &raw)?;
    let after = trial.run(&raw)?;
    if !after.status.success() || after.stdout != before.stdout {
        return Err("restored receipt mismatch".into());
    }
    tmp.close()?;
    println!(
        "{}",
        json!({"rejected":fields.len()+files.len(),"restored":true,"fields":fields,"files":files,
        "report_sha256":sha256_hex(&raw),"scan_sha256":sha256_hex(&src)})
    );
    Ok(())
}
