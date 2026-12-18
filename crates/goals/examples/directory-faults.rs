//! Negative controls on a disposable directory trial copy.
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
const MAX_FILE: u64 = 35 << 20;

struct Trial<'a> {
    checker: &'a str,
    dir: &'a Path,
    flags: BTreeMap<&'a str, &'a str>,
}

impl Trial<'_> {
    fn run(&self, raw: &[u8]) -> Result<Output> {
        fs::write(self.dir.join("report.json"), raw)?;
        let mut cmd = Command::new(self.checker);
        cmd.args(["verify-directory", "--json", "--work"])
            .arg(self.dir)
            .args(["--sha256", &sha256_hex(raw)]);
        for (key, arg) in &self.flags {
            cmd.args([*key, *arg]);
        }
        Ok(cmd.output()?)
    }

    fn reject_raw(&self, raw: &[u8], label: &str, why: &str) -> Result<Value> {
        let out = self.run(raw)?;
        let error = String::from_utf8(out.stderr)?;
        if out.status.code() != Some(1)
            || !out.stdout.is_empty()
            || !error.contains(why)
            || error.contains("panicked")
        {
            return Err(format!("wrong rejection for {label}: {} {error}", out.status).into());
        }
        Ok(json!({"field":label,"reason":error.trim()}))
    }

    fn reject(&self, report: &Value, label: &str, why: &str) -> Result<Value> {
        self.reject_raw(&serde_json::to_vec(report)?, label, why)
    }
}

fn copy_file(source: &Path, target: &Path) -> Result<()> {
    let meta = source.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_FILE {
        return Err(format!("invalid directory file {}", source.display()).into());
    }
    fs::copy(source, target)?;
    Ok(())
}

fn clone_work(source: &Path, target: &Path) -> Result<()> {
    for name in ["sparse", "scattered"] {
        let from = source.join(name);
        if !from.symlink_metadata()?.is_dir() {
            return Err("missing history directory".into());
        }
        let to = target.join(name);
        fs::create_dir(&to)?;
        fs::create_dir(to.join("volume"))?;
        fs::create_dir(to.join("quorum"))?;
        copy_file(&from.join("source.json"), &to.join("source.json"))?;
        let volume = from.join("volume");
        if !volume.symlink_metadata()?.is_dir() {
            return Err("missing volume directory".into());
        }
        for entry in fs::read_dir(&volume)? {
            let entry = entry?;
            copy_file(&entry.path(), &to.join("volume").join(entry.file_name()))?;
        }
    }
    Ok(())
}

fn change(report: &Value, path: &str, new: Value) -> Result<Value> {
    let mut edited = report.clone();
    let field = edited
        .pointer_mut(path)
        .ok_or_else(|| format!("missing {path}"))?;
    if *field == new {
        return Err(format!("ineffective fault at {path}").into());
    }
    *field = new;
    Ok(edited)
}

fn bump(report: &Value, path: &str, delta: i64) -> Result<Value> {
    let old = report
        .pointer(path)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing unsigned at {path}"))?;
    let new = if delta >= 0 {
        old.checked_add(delta as u64)
    } else {
        old.checked_sub(delta.unsigned_abs())
    }
    .ok_or_else(|| format!("underflow at {path}"))?;
    change(report, path, json!(new))
}

fn copy_field(report: &Value, from: &str, to: &str) -> Result<Value> {
    let value = report
        .pointer(from)
        .ok_or_else(|| format!("missing {from}"))?
        .clone();
    change(report, to, value)
}

fn toggle_byte(report: &Value, path: &str) -> Result<Value> {
    let old = report
        .pointer(path)
        .and_then(Value::as_u64)
        .ok_or_else(|| format!("missing byte at {path}"))?;
    let byte = u8::try_from(old).map_err(|_| format!("not a byte at {path}"))?;
    change(report, path, json!(byte ^ 1))
}

fn fields(t: &Trial<'_>, r: &Value) -> Result<Vec<Value>> {
    let mut cases = vec![];
    for (path, new, why) in [
        (
            "/schema",
            json!("qoredb-reference/other/v1"),
            "wrong directory experiment",
        ),
        ("/profile", json!("other"), "wrong directory experiment"),
        ("/histories/0/dense", json!(true), "directory schedule"),
        (
            "/histories/0/opens/0/missing",
            json!(3),
            "directory schedule",
        ),
        (
            "/histories/0/opens/2/missing",
            json!(5),
            "directory schedule",
        ),
        (
            "/histories/0/opens/0/sweeps/0/work",
            json!("Effective"),
            "directory schedule",
        ),
        (
            "/histories/0/opens/0/sweeps/0/width",
            json!(4096),
            "directory schedule",
        ),
        ("/histories/0/build_ns", json!(0), "directory timing"),
        (
            "/histories/0/source/feeds/0",
            json!("0".repeat(64)),
            "directory source",
        ),
        (
            "/histories/0/source/source_sha256",
            json!("0".repeat(64)),
            "directory source",
        ),
        (
            "/histories/0/source/points_sha256",
            json!("0".repeat(64)),
            "directory source",
        ),
        (
            "/histories/0/root_sha256",
            json!("0".repeat(64)),
            "directory root",
        ),
        (
            "/histories/0/opens/0/sweeps/0/answers_sha256",
            json!("0".repeat(64)),
            "directory answers",
        ),
    ] {
        cases.push(t.reject(&change(r, path, new)?, path, why)?);
    }
    let mut short = r.clone();
    let histories = short["histories"]
        .as_array_mut()
        .ok_or("missing histories")?;
    if histories.len() < 2 {
        return Err("short history list".into());
    }
    histories.truncate(1);
    cases.push(t.reject(&short, "/histories length", "wrong directory experiment")?);
    cases.push(t.reject(
        &toggle_byte(r, "/histories/0/opens/1/directory/299")?,
        "/histories/0/opens/1/directory/299",
        "directory bytes",
    )?);
    cases.push(t.reject(
        &toggle_byte(r, "/histories/0/opens/1/directory/120")?,
        "/histories/0/opens/1/directory/120",
        "directory bytes",
    )?);
    cases.push(t.reject(
        &bump(r, "/histories/0/opens/0/sweeps/0/charge/requests", 1)?,
        "/histories/0/opens/0/sweeps/0/charge/requests",
        "directory charge",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/histories/0/opens/0/sweeps/0/before/task_bytes",
            "/histories/0/opens/0/sweeps/0/after/task_bytes",
        )?,
        "/histories/0/opens/0/sweeps/0/after/task_bytes",
        "sector counter",
    )?);
    cases.push(t.reject(
        &copy_field(
            r,
            "/histories/0/opens/0/sweeps/0/before/layers/0/sectors",
            "/histories/0/opens/0/sweeps/0/after/layers/0/sectors",
        )?,
        "/histories/0/opens/0/sweeps/0/after/layers/0/sectors",
        "sector counter",
    )?);
    Ok(cases)
}

fn damage(
    t: &Trial<'_>,
    raw: &[u8],
    name: &str,
    why: &str,
    edit: impl FnOnce(&[u8]) -> Result<Vec<u8>>,
) -> Result<Value> {
    let path = t.dir.join(name);
    let old = fs::read(&path)?;
    fs::write(&path, edit(&old)?)?;
    let result = t.reject_raw(raw, name, why);
    fs::write(&path, &old)?;
    result
}

fn files(t: &Trial<'_>, raw: &[u8]) -> Result<Vec<Value>> {
    let mut cases = vec![];
    cases.push(damage(
        t,
        raw,
        "sparse/source.json",
        "evidence digest changed",
        |old| {
            let mut bytes = old.to_vec();
            if bytes.is_empty() {
                return Err("empty source".into());
            }
            let at = bytes.len() / 2;
            bytes[at] ^= 1;
            Ok(bytes)
        },
    )?);
    cases.push(damage(
        t,
        raw,
        "sparse/volume/0.keys",
        "evidence digest changed",
        |old| {
            if old.len() <= 1 {
                return Err("short keys".into());
            }
            Ok(old[..old.len() / 2].to_vec())
        },
    )?);
    cases.push(damage(
        t,
        raw,
        "sparse/volume/1.pack",
        "evidence digest changed",
        |old| {
            let seg = old.len() / 8;
            if seg == 0 || seg * 2 > old.len() {
                return Err("short pack".into());
            }
            let mut bytes = Vec::with_capacity(old.len());
            bytes.extend_from_slice(&old[seg..seg * 2]);
            bytes.extend_from_slice(&old[..seg]);
            bytes.extend_from_slice(&old[seg * 2..]);
            Ok(bytes)
        },
    )?);
    cases.push(damage(
        t,
        raw,
        "sparse/volume/0.root",
        "evidence digest changed",
        |old| {
            if old.len() != 8 * 1065 {
                return Err("unexpected root bytes".into());
            }
            let mut bytes = Vec::with_capacity(old.len());
            bytes.extend_from_slice(&old[1065..]);
            bytes.extend_from_slice(&old[..1065]);
            Ok(bytes)
        },
    )?);
    cases.push(damage(
        t,
        raw,
        "sparse/volume/2.pack",
        "evidence digest changed",
        |old| {
            let seg = old.len() / 8;
            let at = seg * 5 + 17;
            if seg == 0 || at >= old.len() {
                return Err("short later pack".into());
            }
            let mut bytes = old.to_vec();
            bytes[at] ^= 1;
            Ok(bytes)
        },
    )?);
    let deleted = t.dir.join("sparse/volume/4.pack");
    let old = fs::read(&deleted)?;
    fs::remove_file(&deleted)?;
    let result = t.reject_raw(raw, "sparse/volume/4.pack", "directory inventory");
    fs::write(&deleted, &old)?;
    cases.push(result?);
    let alias = t.dir.join("sparse/volume/1.root");
    let old = fs::read(&alias)?;
    fs::remove_file(&alias)?;
    symlink("0.root", &alias)?;
    let result = t.reject_raw(raw, "sparse/volume/1.root", "aliased directory file");
    fs::remove_file(&alias)?;
    fs::write(&alias, &old)?;
    cases.push(result?);
    Ok(cases)
}

fn main() -> Result<()> {
    let args = env::args()
        .skip(1)
        .filter(|a| a != "--json")
        .collect::<Vec<_>>();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-directory FLAGS".into());
    };
    if command != "verify-directory" || !rest.len().is_multiple_of(2) {
        return Err("invalid arguments".into());
    }
    let mut flags = BTreeMap::new();
    for [key, val] in rest.as_chunks::<2>().0 {
        if flags.insert(key.as_str(), val.as_str()).is_some() {
            return Err("duplicate flag".into());
        }
    }
    let pin = flags.remove("--sha256").ok_or("missing report pin")?;
    let work = Path::new(flags.remove("--work").ok_or("missing trial")?);
    let path = work.join("report.json");
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 4 << 20 {
        return Err("invalid report".into());
    }
    let raw = fs::read(&path)?;
    if sha256_hex(&raw) != pin {
        return Err("different report".into());
    }
    let tmp = tempfile::tempdir()?;
    clone_work(work, tmp.path())?;
    let trial = Trial {
        checker,
        dir: tmp.path(),
        flags,
    };
    let before = trial.run(&raw)?;
    if !before.status.success() {
        return Err(String::from_utf8(before.stderr)?.into());
    }
    let receipt: Value = serde_json::from_slice(&before.stdout)?;
    if receipt["verified"] != true || receipt["report_sha256"] != pin {
        return Err("unexpected clean result".into());
    }
    let report: Value = serde_json::from_slice(&raw)?;
    let mut cases = fields(&trial, &report)?;
    cases.extend(files(&trial, &raw)?);
    let after = trial.run(&raw)?;
    if !after.status.success() {
        return Err("restored run failed".into());
    }
    let restored: Value = serde_json::from_slice(&after.stdout)?;
    if restored["verified"] != true
        || restored["report_sha256"] != pin
        || after.stdout != before.stdout
    {
        return Err("restored receipt mismatch".into());
    }
    tmp.close()?;
    println!(
        "{}",
        json!({"rejected":cases.len(),"restored":true,"fields":cases,"report_sha256":pin,
        "receipt_sha256":sha256_hex(&after.stdout)})
    );
    Ok(())
}
