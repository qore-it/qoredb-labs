//! Re-pin mutations of the value trial and its independently captured scan pass.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Replay<'a> {
    checker: &'a str,
    dir: &'a Path,
    flags: BTreeMap<&'a str, &'a str>,
}

fn copy(input: &Path, out: &Path, depth: u8) -> Result<()> {
    if depth > 8 || !input.symlink_metadata()?.is_dir() {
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
            return Err("redirected or oversized trial file".into());
        }
    }
    Ok(())
}

impl Replay<'_> {
    fn run(&self, original: &[u8], scan: &[u8]) -> Result<Output> {
        let value = self.dir.join("values");
        let path = self.dir.join("scan");
        fs::write(value.join("report.json"), original)?;
        fs::write(path.join("report.json"), scan)?;
        let mut cmd = Command::new(self.checker);
        cmd.args(["verify-value", "--json", "--work"])
            .arg(&value)
            .args(["--sha256", &sha256_hex(original), "--scan"])
            .arg(&path)
            .args(["--scan-sha256", &sha256_hex(scan)]);
        for (key, arg) in &self.flags {
            cmd.args([key, arg]);
        }
        Ok(cmd.output()?)
    }
    fn reject(&self, v: &Value, s: &Value, name: &str, why: &str) -> Result<Value> {
        let raw = serde_json::to_vec(v)?;
        let mut bound = s.clone();
        bound["source_sha256"] = json!(sha256_hex(&raw));
        let out = self.run(&raw, &serde_json::to_vec(&bound)?)?;
        let error = String::from_utf8(out.stderr)?;
        if out.status.code() != Some(1) || !out.stdout.is_empty() || !error.contains(why) {
            return Err(format!("wrong rejection for {name}: {} {error}", out.status).into());
        }
        Ok(json!({"case":name,"reason":error.trim()}))
    }
}

fn alter(v: &Value, path: &str, change: Value) -> Result<Value> {
    let mut edited = v.clone();
    let field = edited
        .pointer_mut(path)
        .ok_or_else(|| format!("missing {path}"))?;
    if field == &change {
        return Err(format!("ineffective fault at {path}").into());
    }
    *field = change;
    Ok(edited)
}

fn fields(t: &Replay<'_>, r: &Value, s: &Value) -> Result<Vec<Value>> {
    let mut cases = vec![];
    for (key, new, why) in [
        ("/qualification", json!("yes"), "invalid value study"),
        ("/mount_sha256", json!("0".repeat(64)), "digest changed"),
        ("/histories/0/source/head", json!("other"), "linked tip"),
        ("/histories/0/source/feeds/4", json!("other"), "delivery"),
        (
            "/histories/0/source/points_sha256",
            json!("other"),
            "temporal selection",
        ),
        (
            "/histories/0/source/retries_sha256",
            json!("other"),
            "reopened retries",
        ),
        (
            "/histories/0/source/source_sha256",
            json!("other"),
            "transcript",
        ),
        (
            "/histories/0/layouts/0/cohorts",
            json!(8),
            "generation schedule",
        ),
        (
            "/histories/0/layouts/0/cases/0/root_sha256",
            json!("changed"),
            "generation seal",
        ),
        (
            "/histories/0/layouts/0/cases/0/restored_sha256",
            json!("changed"),
            "reopened series",
        ),
        (
            "/histories/0/layouts/0/cases/0/recovered_ns",
            json!(0),
            "acquisition",
        ),
        (
            "/histories/0/layouts/0/cases/0/sweeps/0/bill/physical",
            json!(0),
            "page charges",
        ),
        (
            "/histories/0/layouts/0/cases/0/sweeps/1/bill/credited",
            json!(0),
            "verification credit",
        ),
        (
            "/histories/0/layouts/0/cases/0/sweeps/2/bill/roles/0",
            json!(0),
            "page charges",
        ),
        (
            "/histories/0/layouts/0/cases/0/sweeps/3/bill/credited",
            json!(8),
            "verification credit",
        ),
        (
            "/histories/0/layouts/0/cases/0/sweeps/4/bill/unavailable",
            json!(0),
            "missing coverage",
        ),
        (
            "/histories/0/layouts/0/replacement/written",
            json!(0),
            "repair",
        ),
        (
            "/histories/0/layouts/0/replacement/checked",
            json!(1),
            "recheck bill",
        ),
        (
            "/histories/1/layouts/2/cases/0/sweeps/1/values_sha256",
            json!("mismatch"),
            "previous link",
        ),
        (
            "/histories/2/source/domain",
            r["histories"][1]["source"]["domain"].clone(),
            "repeated domain",
        ),
    ] {
        cases.push(t.reject(&alter(r, key, new)?, s, key, why)?);
    }
    for (key, value, why) in [
        ("/binary_sha256", json!("0".repeat(64)), "digest changed"),
        ("/passes/0/root_sha256", json!("stale"), "scan binding"),
        ("/passes/0/elapsed_ns", json!(0), "clock"),
        ("/passes/0/pages/0", json!(0), "scan page"),
        ("/passes/1/omitted", json!(0), "scan binding"),
        ("/passes/1/missing_pages", json!(0), "absent credit"),
        ("/passes/1/values_sha256", json!("bad"), "exported versions"),
        ("/passes/1/root_bytes", json!(0), "scan page"),
    ] {
        cases.push(t.reject(r, &alter(s, key, value)?, key, why)?);
    }
    Ok(cases)
}

fn corrupt(t: &Replay<'_>, r: &Value, s: &Value) -> Result<Vec<Value>> {
    let mut cases = vec![];
    let root = t.dir.join("values/Open/Dense-1-2");
    for (file, at) in [
        ("0/0.pack", 0),
        ("0/1.pack", 1000),
        ("0/3.pack", 0),
        ("0/1.root", 8),
        ("damaged", 0),
        ("repaired", 0),
    ] {
        let path = root.join(file);
        let old = fs::read(&path)?;
        let mut changed = old.clone();
        changed[at] ^= 1;
        fs::write(&path, changed)?;
        cases.push(t.reject(r, s, file, "digest changed")?);
        fs::write(&path, old)?;
    }
    let path = root.join("0/2.root");
    let old = fs::read(&path)?;
    fs::remove_file(&path)?;
    fs::hard_link(root.join("0/0.root"), &path)?;
    cases.push(t.reject(r, s, "duplicate file", "aliased value file")?);
    fs::remove_file(&path)?;
    fs::write(&path, old)?;
    Ok(cases)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).filter(|s| s != "--json").collect();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-value FLAGS".into());
    };
    if command != "verify-value" || !rest.len().is_multiple_of(2) {
        return Err("wrong verification arguments".into());
    }
    let mut flags = BTreeMap::new();
    for [key, arg] in rest.as_chunks::<2>().0 {
        if flags.insert(key.as_str(), arg.as_str()).is_some() {
            return Err("duplicate argument".into());
        }
    }
    let work = Path::new(flags.remove("--work").ok_or("missing work")?);
    let scans = Path::new(flags.remove("--scan").ok_or("missing scan")?);
    let raw = fs::read(work.join("report.json"))?;
    let src = fs::read(scans.join("report.json"))?;
    if flags.remove("--sha256") != Some(sha256_hex(&raw).as_str())
        || flags.remove("--scan-sha256") != Some(sha256_hex(&src).as_str())
    {
        return Err("wrong evidence pin".into());
    }
    let tmp = tempfile::tempdir()?;
    let trial = Replay {
        checker,
        dir: tmp.path(),
        flags,
    };
    copy(work, &trial.dir.join("values"), 0)?;
    fs::create_dir(trial.dir.join("scan"))?;
    let before = trial.run(&raw, &src)?;
    if !before.status.success() {
        return Err(String::from_utf8(before.stderr)?.into());
    }
    let report = serde_json::from_slice(&raw)?;
    let scan = serde_json::from_slice(&src)?;
    let fields = fields(&trial, &report, &scan)?;
    let files = corrupt(&trial, &report, &scan)?;
    let after = trial.run(&raw, &src)?;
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
