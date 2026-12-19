//! Disposable copies for negative controls on live storage studies.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
    path::Path,
    process::{Command, Output},
};

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub const MAX_REPORT: u64 = 4 << 20;
pub const MAX_FILE: u64 = 8 << 20;

pub struct Trial<'a> {
    checker: &'a str,
    command: &'a str,
    pub(super) dir: &'a Path,
    flags: BTreeMap<&'a str, &'a str>,
}

impl Trial<'_> {
    pub fn run(&self, raw: &[u8], pin: &str) -> Result<Output> {
        store(&self.dir.join("report.json"), raw)?;
        let mut cmd = Command::new(self.checker);
        cmd.args([self.command, "--json", "--work"])
            .arg(self.dir)
            .args(["--sha256", pin]);
        for (key, arg) in &self.flags {
            cmd.args([*key, *arg]);
        }
        Ok(cmd.output()?)
    }

    pub fn reject_raw(&self, raw: &[u8], label: &str, why: &str) -> Result<Value> {
        check(self.run(raw, &sha256_hex(raw))?, label, why)
    }

    pub fn reject(&self, report: &Value, label: &str, why: &str) -> Result<Value> {
        self.reject_raw(&serde_json::to_vec(report)?, label, why)
    }
}

pub fn check(out: Output, label: &str, why: &str) -> Result<Value> {
    let error = String::from_utf8(out.stderr)?;
    let ok = out.status.code() == Some(1)
        && out.stdout.is_empty()
        && error.contains(why)
        && !error.contains("panicked");
    if !ok {
        return Err(format!("wrong refusal for {label}: {} {error}", out.status).into());
    }
    Ok(json!({"field": label, "reason": error.trim()}))
}

pub fn store(path: &Path, bytes: &[u8]) -> Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.file_type().is_symlink() => fs::remove_file(path)?,
        Ok(_) => fs::set_permissions(path, fs::Permissions::from_mode(0o600))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }
    fs::write(path, bytes)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o400))?;
    Ok(())
}

fn make_dir(path: &Path) -> Result<()> {
    fs::create_dir(path)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

pub fn clone_work(source: &Path, target: &Path) -> Result<()> {
    fs::set_permissions(target, fs::Permissions::from_mode(0o700))?;
    for history in ["sparse", "scattered"] {
        let base = source.join(history);
        if !base.symlink_metadata()?.is_dir() {
            return Err(format!("missing history {}", base.display()).into());
        }
        let to = target.join(history);
        make_dir(&to)?;
        for volume in ["0", "1"] {
            let from = base.join(volume);
            if !from.symlink_metadata()?.is_dir() {
                return Err(format!("missing volume {}", from.display()).into());
            }
            let dest = to.join(volume);
            make_dir(&dest)?;
            let mut count = 0usize;
            for entry in fs::read_dir(&from)? {
                let entry = entry?;
                let path = entry.path();
                let meta = path.symlink_metadata()?;
                if !(meta.is_file()
                    && meta.nlink() == 1
                    && meta.len() > 0
                    && meta.len() <= MAX_FILE)
                {
                    return Err(format!("invalid fence file {}", path.display()).into());
                }
                let out = dest.join(entry.file_name());
                fs::copy(&path, &out)?;
                fs::set_permissions(&out, fs::Permissions::from_mode(0o400))?;
                count += 1;
            }
            if count != 11 {
                return Err(format!("unexpected fence file count {count}").into());
            }
        }
    }
    Ok(())
}

fn overlap_dir(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() || meta.mode() & 0o022 != 0 {
        return Err(format!("invalid overlap directory {}", path.display()).into());
    }
    Ok(())
}

fn overlap_file(source: &Path, target: &Path) -> Result<()> {
    let meta = source.symlink_metadata()?;
    if !(meta.is_file()
        && meta.nlink() == 1
        && meta.mode() & 0o222 == 0
        && meta.len() > 0
        && meta.len() <= MAX_FILE)
    {
        return Err(format!("invalid overlap file {}", source.display()).into());
    }
    fs::copy(source, target)?;
    fs::set_permissions(target, fs::Permissions::from_mode(0o400))?;
    Ok(())
}

fn clone_overlap(source: &Path, target: &Path, arms: &[&str]) -> Result<()> {
    fs::set_permissions(target, fs::Permissions::from_mode(0o700))?;
    for history in ["sparse", "scattered"] {
        let base = source.join(history);
        overlap_dir(&base)?;
        let to = target.join(history);
        make_dir(&to)?;
        for &arm in arms {
            let from = base.join(arm);
            overlap_dir(&from)?;
            let dest = to.join(arm);
            make_dir(&dest)?;
            overlap_file(&from.join("ACTIVE"), &dest.join("ACTIVE"))?;
            let from_slots = from.join("slots");
            overlap_dir(&from_slots)?;
            let dest_slots = dest.join("slots");
            make_dir(&dest_slots)?;
            let mut seen = BTreeSet::new();
            for entry in fs::read_dir(&from_slots)? {
                let entry = entry?;
                let name = entry
                    .file_name()
                    .into_string()
                    .map_err(|_| "non-UTF-8 overlap slot")?;
                let parts = name.split('-').collect::<Vec<_>>();
                let valid = parts.len() == 3
                    && matches!(parts[0], "0" | "1")
                    && matches!(parts[1], "0" | "1" | "2" | "3" | "4")
                    && matches!(parts[2], "0" | "1")
                    && seen.insert(name.clone());
                if !valid {
                    return Err(format!("invalid overlap slot {name}").into());
                }
                let role = parts[1].parse::<usize>()?;
                let from_slot = entry.path();
                overlap_dir(&from_slot)?;
                let dest_slot = dest_slots.join(&name);
                make_dir(&dest_slot)?;
                for item in fs::read_dir(&from_slot)? {
                    let item = item?;
                    let file = item
                        .file_name()
                        .into_string()
                        .map_err(|_| "non-UTF-8 overlap file")?;
                    let expected = file == format!("{role}.pack")
                        || (role < 3
                            && (file == format!("{role}.keys") || file == format!("{role}.root")));
                    if !expected {
                        return Err(format!("unexpected overlap file {file}").into());
                    }
                    overlap_file(&item.path(), &dest_slot.join(&file))?;
                }
            }
            if seen.len() != 20 {
                return Err(format!("unexpected overlap slot count {}", seen.len()).into());
            }
        }
    }
    Ok(())
}

pub fn change(report: &Value, path: &str, new: Value) -> Result<Value> {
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

pub fn bump(report: &Value, path: &str, delta: i64) -> Result<Value> {
    let old = report
        .pointer(path)
        .and_then(Value::as_u64)
        .ok_or("missing u64")?;
    let new = old.checked_add_signed(delta).ok_or("counter overflow")?;
    change(report, path, json!(new))
}

pub fn copy_field(report: &Value, from: &str, to: &str) -> Result<Value> {
    let value = report
        .pointer(from)
        .ok_or_else(|| format!("missing {from}"))?
        .clone();
    change(report, to, value)
}

pub fn truncate(report: &Value, path: &str, len: usize) -> Result<Value> {
    let mut edited = report.clone();
    let list = edited
        .pointer_mut(path)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| format!("missing {path}"))?;
    if list.len() <= len {
        return Err(format!("ineffective truncation at {path}").into());
    }
    list.truncate(len);
    Ok(edited)
}

pub fn writable(
    trial: &Trial<'_>,
    raw: &[u8],
    name: &str,
    label: &str,
    why: &str,
) -> Result<Value> {
    let path = trial.dir.join(name);
    let old = path.symlink_metadata()?.mode() & 0o777;
    if old != 0o400 {
        return Err("unexpected initial mode".into());
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let result = trial.reject_raw(raw, label, why);
    fs::set_permissions(&path, fs::Permissions::from_mode(old))?;
    result
}

pub fn alias(
    trial: &Trial<'_>,
    raw: &[u8],
    name: &str,
    target: &str,
    label: &str,
    why: &str,
) -> Result<Value> {
    let path = trial.dir.join(name);
    let old = fs::read(&path)?;
    fs::remove_file(&path)?;
    symlink(target, &path)?;
    let result = trial.reject_raw(raw, label, why);
    fs::remove_file(&path)?;
    store(&path, &old)?;
    result
}

pub fn corrupt(trial: &Trial<'_>, raw: &[u8], name: &str, label: &str, why: &str) -> Result<Value> {
    let path = trial.dir.join(name);
    let old = fs::read(&path)?;
    if old.is_empty() {
        return Err("empty pack".into());
    }
    let mut bytes = old.clone();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    store(&path, &bytes)?;
    let result = trial.reject_raw(raw, label, why);
    store(&path, &old)?;
    result
}

fn clone_early(source: &Path, target: &Path) -> Result<()> {
    clone_overlap(source, target, &["early", "late"])
}

fn clone_pair(source: &Path, target: &Path) -> Result<()> {
    clone_overlap(source, target, &["shared", "separate"])
}

fn clone_retire(source: &Path, target: &Path) -> Result<()> {
    clone_overlap(source, target, &["inline", "queued"])
}

fn clone_admit(source: &Path, target: &Path) -> Result<()> {
    clone_overlap(source, target, &["combined", "split", "pool"])
}

fn clone_readback(source: &Path, target: &Path) -> Result<()> {
    clone_overlap(source, target, &["held", "pinned", "wave"])
}

pub fn execute<F>(command: &str, required_flags: &[&str], controls: F) -> Result<()>
where
    F: FnOnce(&Trial<'_>, &[u8], &Value, &str) -> Result<Vec<Value>>,
{
    let clone: fn(&Path, &Path) -> Result<()> = match command {
        "verify-overlap" => clone_early,
        "verify-pair" => clone_pair,
        "verify-retire" => clone_retire,
        "verify-admit" => clone_admit,
        "verify-readback" => clone_readback,
        _ => clone_work,
    };
    execute_with(command, required_flags, clone, controls)
}

fn execute_with<F>(
    command: &str,
    required_flags: &[&str],
    clone: fn(&Path, &Path) -> Result<()>,
    controls: F,
) -> Result<()>
where
    F: FnOnce(&Trial<'_>, &[u8], &Value, &str) -> Result<Vec<Value>>,
{
    let args = env::args()
        .skip(1)
        .filter(|a| a != "--json")
        .collect::<Vec<_>>();
    let [checker, selected, rest @ ..] = args.as_slice() else {
        return Err(format!("expected CHECKER {command} FLAGS").into());
    };
    if selected.as_str() != command || !rest.len().is_multiple_of(2) {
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
    for required in required_flags {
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
    clone(work, tmp.path())?;
    let trial = Trial {
        checker: checker.as_str(),
        command,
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
    let cases = controls(&trial, &raw, &report, pin)?;
    let after = trial.run(&raw, pin)?;
    if !after.status.success() {
        return Err(String::from_utf8(after.stderr)?.into());
    }
    let restored: Value = serde_json::from_slice(&after.stdout)?;
    let clean = after.stdout == before.stdout
        && restored["verified"] == true
        && restored["report_sha256"] == pin;
    if !clean {
        return Err("restored receipt mismatch".into());
    }
    tmp.close()?;
    println!(
        "{}",
        json!({"rejected": cases.len(), "restored": true, "fields": cases,
            "receipt_sha256": sha256_hex(&after.stdout), "report_sha256": pin})
    );
    Ok(())
}
