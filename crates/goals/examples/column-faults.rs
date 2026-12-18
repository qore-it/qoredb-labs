//! Negative controls on a disposable D054 split-column trial copy.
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
const MAX_REPORT: u64 = 4 << 20;
const MAX_FILE: u64 = 8 << 20;

struct Trial<'a> {
    checker: &'a str,
    dir: &'a Path,
    flags: BTreeMap<&'a str, &'a str>,
}

impl Trial<'_> {
    fn run(&self, raw: &[u8], pin: &str) -> Result<Output> {
        fs::write(self.dir.join("report.json"), raw)?;
        let mut cmd = Command::new(self.checker);
        cmd.args(["verify-columns", "--json", "--work"])
            .arg(self.dir);
        cmd.args(["--sha256", pin]);
        for (key, arg) in &self.flags {
            cmd.args([*key, *arg]);
        }
        Ok(cmd.output()?)
    }

    fn reject_raw(&self, raw: &[u8], label: &str, why: &str) -> Result<Value> {
        let out = self.run(raw, &sha256_hex(raw))?;
        check(out, label, why)
    }

    fn reject(&self, report: &Value, label: &str, why: &str) -> Result<Value> {
        self.reject_raw(&serde_json::to_vec(report)?, label, why)
    }
}

fn check(out: Output, label: &str, why: &str) -> Result<Value> {
    let error = String::from_utf8(out.stderr)?;
    if out.status.code() != Some(1)
        || !out.stdout.is_empty()
        || !error.contains(why)
        || error.contains("panicked")
    {
        return Err(format!("wrong refusal for {label}: {} {error}", out.status).into());
    }
    Ok(json!({"field":label,"reason":error.trim()}))
}

fn clone_work(source: &Path, target: &Path) -> Result<()> {
    for history in ["sparse", "scattered"] {
        let to = target.join(history);
        fs::create_dir(&to)?;
        for volume in ["0", "1"] {
            let from = source.join(history).join(volume);
            if !from.symlink_metadata()?.is_dir() {
                return Err(format!("missing volume {}", from.display()).into());
            }
            let dest = to.join(volume);
            fs::create_dir(&dest)?;
            let mut count = 0usize;
            for entry in fs::read_dir(&from)? {
                let entry = entry?;
                let path = entry.path();
                let meta = path.symlink_metadata()?;
                if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_FILE {
                    return Err(format!("invalid column file {}", path.display()).into());
                }
                fs::copy(&path, dest.join(entry.file_name()))?;
                count += 1;
            }
            if count != 11 {
                return Err(format!("unexpected column file count {count}").into());
            }
        }
    }
    Ok(())
}

fn change(report: &Value, path: &str, new: Value) -> Result<Value> {
    let mut edited = report.clone();
    let field = edited.pointer_mut(path).ok_or("missing field")?;
    if *field == new {
        return Err("ineffective fault".into());
    }
    *field = new;
    Ok(edited)
}

fn bump(report: &Value, path: &str, delta: i64) -> Result<Value> {
    let old = report
        .pointer(path)
        .and_then(Value::as_u64)
        .ok_or("missing unsigned")?;
    let new = old.checked_add_signed(delta).ok_or("counter overflow")?;
    change(report, path, json!(new))
}

fn copy_field(report: &Value, from: &str, to: &str) -> Result<Value> {
    let value = report.pointer(from).ok_or("missing source")?.clone();
    change(report, to, value)
}

fn edit_byte(report: &Value, path: &str, f: impl FnOnce(u8) -> u8) -> Result<Value> {
    let old = report
        .pointer(path)
        .and_then(Value::as_u64)
        .ok_or("missing byte")?;
    let byte = u8::try_from(old).map_err(|_| "not a byte")?;
    change(report, path, json!(f(byte)))
}

fn last_leaf_byte(report: &Value, path: &str) -> Result<Value> {
    let len = report
        .pointer(path)
        .and_then(Value::as_array)
        .map(Vec::len)
        .ok_or("missing leaf")?;
    let at = len.checked_sub(1).ok_or("empty leaf")?;
    edit_byte(report, &format!("{path}/{at}"), |b| b ^ 1)
}

fn shifted_owner_charge(report: &Value) -> Result<Value> {
    let mut edited = report.clone();
    let data = edited
        .pointer_mut("/histories/0/opens/0/sweeps/0/charge/data")
        .and_then(Value::as_array_mut)
        .ok_or("missing charge roles")?;
    let [first, second, ..] = data.as_mut_slice() else {
        return Err("short charge roles".into());
    };
    let (x, y) = (
        first.as_u64().ok_or("missing charge role")?,
        second.as_u64().ok_or("missing charge role")?,
    );
    if x == 0 {
        return Err("empty charge role".into());
    }
    *first = json!(x - 1);
    *second = json!(y.checked_add(1).ok_or("role overflow")?);
    Ok(edited)
}

fn corrupt(trial: &Trial<'_>, raw: &[u8], name: &str, label: &str) -> Result<Value> {
    let path = trial.dir.join(name);
    let old = fs::read(&path)?;
    if old.is_empty() {
        return Err("empty column file".into());
    }
    let mut bytes = old.clone();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    fs::write(&path, &bytes)?;
    let result = trial.reject_raw(raw, label, "evidence digest changed");
    fs::write(&path, &old)?;
    result
}

fn alias(trial: &Trial<'_>, raw: &[u8], name: &str) -> Result<Value> {
    let path = trial.dir.join(name);
    let old = fs::read(&path)?;
    fs::remove_file(&path)?;
    symlink("0.root", &path)?;
    let result = trial.reject_raw(raw, "aliased volume file", "aliased directory file");
    fs::remove_file(&path)?;
    fs::write(&path, &old)?;
    result
}

fn swap(trial: &Trial<'_>, raw: &[u8]) -> Result<Value> {
    let (a, b) = (
        trial.dir.join("sparse/0/1.root"),
        trial.dir.join("sparse/1/1.root"),
    );
    let (old_a, old_b) = (fs::read(&a)?, fs::read(&b)?);
    fs::write(&a, &old_b)?;
    fs::write(&b, &old_a)?;
    let result = trial.reject_raw(raw, "swapped volume", "evidence digest changed");
    fs::write(&a, &old_a)?;
    fs::write(&b, &old_b)?;
    result
}

fn faults(trial: &Trial<'_>, raw: &[u8], report: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| trial.reject(&change(report, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| trial.reject(&bump(report, p, d)?, l, w);
    c.push(f(
        "/qualification",
        "wrong column trial",
        json!("promoted"),
        "wrong column trial",
    )?);
    c.push(f(
        "/histories/0/root_sha256",
        "ordered root prefix",
        json!("0".repeat(64)),
        "column schedule: history",
    )?);
    c.push(f(
        "/histories/0/split_ns",
        "split timing",
        json!(0),
        "column timing: split",
    )?);
    c.push(f(
        "/histories/0/opens/0/elapsed_ns",
        "acquisition clock",
        json!(0),
        "column acquisition",
    )?);
    c.push(f(
        "/histories/0/opens/2/missing/0",
        "omitted roles",
        json!(0),
        "column schedule: open",
    )?);
    c.push(f(
        "/histories/0/opens/0/sweeps/0/answers_sha256",
        "query result",
        json!("0".repeat(64)),
        "column answers",
    )?);
    c.push(f(
        "/histories/0/opens/0/sweeps/0/width",
        "probe width",
        json!(4096),
        "column schedule: probe",
    )?);
    c.push(f(
        "/histories/0/opens/0/sweeps/0/elapsed_ns",
        "sweep timing",
        json!(0),
        "column timing",
    )?);
    c.push(f(
        "/directory_sha256",
        "directory evidence pin",
        json!("0".repeat(64)),
        "evidence digest changed",
    )?);
    c.push(b(
        "/histories/0/opens/0/minimum",
        "global minimum",
        1,
        "column prefix differs",
    )?);
    c.push(trial.reject(
        &edit_byte(report, "/histories/0/opens/0/leaves/0/32", |v| v | 1)?,
        "leaf false older time",
        "column prefix differs",
    )?);
    c.push(trial.reject(
        &edit_byte(report, "/histories/0/opens/0/leaves/1/0", |v| {
            v & v.wrapping_sub(1)
        })?,
        "leaf key absence",
        "column prefix differs",
    )?);
    c.push(trial.reject(
        &last_leaf_byte(report, "/histories/0/opens/0/leaves/1")?,
        "last per-volume key mask",
        "column prefix differs",
    )?);
    c.push(trial.reject(
        &edit_byte(report, "/histories/1/opens/1/directories/0/133", |v| v ^ 1)?,
        "time span",
        "column directory differs",
    )?);
    c.push(trial.reject(
        &edit_byte(report, "/histories/1/opens/1/directories/0/823", |v| v ^ 1)?,
        "last time residual",
        "column directory differs",
    )?);
    c.push(trial.reject(
        &edit_byte(report, "/histories/1/opens/1/directories/1/567", |v| v ^ 1)?,
        "last key mask",
        "column directory differs",
    )?);
    c.push(b(
        "/histories/0/opens/0/sweeps/0/prior_winners",
        "earlier winner",
        1,
        "column predecessor accounting",
    )?);
    c.push(b(
        "/histories/0/opens/0/sweeps/0/cross_links",
        "cross links",
        1,
        "column predecessor accounting",
    )?);
    c.push(b(
        "/histories/0/opens/0/sweeps/0/charge/data/0",
        "short owner charge",
        -1,
        "column charge",
    )?);
    c.push(trial.reject(
        &shifted_owner_charge(report)?,
        "changed owner charge",
        "column charge",
    )?);
    c.push(b(
        "/histories/0/opens/1/sweeps/0/charge/keys",
        "altered lookups",
        1,
        "column charge",
    )?);
    c.push(trial.reject(
        &copy_field(
            report,
            "/histories/0/opens/0/sweeps/0/before/task_bytes",
            "/histories/0/opens/0/sweeps/0/after/task_bytes",
        )?,
        "short task counter",
        "sector counter",
    )?);
    c.push(corrupt(
        trial,
        raw,
        "scattered/1/4.pack",
        "nonwinning volume corruption",
    )?);
    c.push(alias(trial, raw, "sparse/0/1.root")?);
    c.push(swap(trial, raw)?);
    let stale = change(report, "/qualification", json!("promoted"))?;
    let stale_out = trial.run(&serde_json::to_vec(&stale)?, pin)?;
    c.push(check(
        stale_out,
        "stale report pin",
        "evidence digest changed",
    )?);
    Ok(c)
}

fn main() -> Result<()> {
    let args = env::args()
        .skip(1)
        .filter(|a| a != "--json")
        .collect::<Vec<_>>();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-columns FLAGS".into());
    };
    if command != "verify-columns" || !rest.len().is_multiple_of(2) {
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
    for required in ["--bin", "--directory", "--directory-bin"] {
        if !flags.contains_key(required) {
            return Err(format!("missing {required}").into());
        }
    }
    let path = work.join("report.json");
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_REPORT {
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
    let before = trial.run(&raw, pin)?;
    if !before.status.success() {
        return Err(String::from_utf8(before.stderr)?.into());
    }
    let receipt: Value = serde_json::from_slice(&before.stdout)?;
    if receipt["verified"] != true || receipt["report_sha256"] != pin {
        return Err("unexpected clean result".into());
    }
    let report: Value = serde_json::from_slice(&raw)?;
    let cases = faults(&trial, &raw, &report, pin)?;
    let after = trial.run(&raw, pin)?;
    if !after.status.success() {
        return Err("restored run failed".into());
    }
    let restored: Value = serde_json::from_slice(&after.stdout)?;
    if after.stdout != before.stdout
        || restored["verified"] != true
        || restored["report_sha256"] != pin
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
