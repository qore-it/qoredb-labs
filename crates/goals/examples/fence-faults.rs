//! Negative controls on a disposable D055 fence trial copy.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::{MetadataExt, PermissionsExt, symlink},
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
        store(&self.dir.join("report.json"), raw)?;
        let mut cmd = Command::new(self.checker);
        cmd.args(["verify-fence", "--json", "--work"])
            .arg(self.dir)
            .args(["--sha256", pin]);
        for (key, arg) in &self.flags {
            cmd.args([*key, *arg]);
        }
        Ok(cmd.output()?)
    }

    fn reject_raw(&self, raw: &[u8], label: &str, why: &str) -> Result<Value> {
        check(self.run(raw, &sha256_hex(raw))?, label, why)
    }

    fn reject(&self, report: &Value, label: &str, why: &str) -> Result<Value> {
        self.reject_raw(&serde_json::to_vec(report)?, label, why)
    }
}

fn check(out: Output, label: &str, why: &str) -> Result<Value> {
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

fn store(path: &Path, bytes: &[u8]) -> Result<()> {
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

fn clone_work(source: &Path, target: &Path) -> Result<()> {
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
        .ok_or("missing u64")?;
    let new = old.checked_add_signed(delta).ok_or("counter overflow")?;
    change(report, path, json!(new))
}

fn copy_field(report: &Value, from: &str, to: &str) -> Result<Value> {
    let value = report
        .pointer(from)
        .ok_or_else(|| format!("missing {from}"))?
        .clone();
    change(report, to, value)
}

fn writable(t: &Trial<'_>, raw: &[u8]) -> Result<Value> {
    let path = t.dir.join("scattered/0/4.pack");
    let old = path.symlink_metadata()?.mode() & 0o777;
    if old != 0o400 {
        return Err("unexpected initial mode".into());
    }
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let result = t.reject_raw(raw, "writable fence file", "fence immutable");
    fs::set_permissions(&path, fs::Permissions::from_mode(old))?;
    result
}

fn alias(t: &Trial<'_>, raw: &[u8]) -> Result<Value> {
    let path = t.dir.join("sparse/0/2.root");
    let old = fs::read(&path)?;
    fs::remove_file(&path)?;
    symlink("0.root", &path)?;
    let result = t.reject_raw(raw, "aliased fence file", "fence immutable");
    fs::remove_file(&path)?;
    store(&path, &old)?;
    result
}

fn corrupt(t: &Trial<'_>, raw: &[u8]) -> Result<Value> {
    let path = t.dir.join("scattered/1/4.pack");
    let old = fs::read(&path)?;
    if old.is_empty() {
        return Err("empty pack".into());
    }
    let mut bytes = old.clone();
    let at = bytes.len() / 2;
    bytes[at] ^= 1;
    store(&path, &bytes)?;
    let result = t.reject_raw(raw, "modified nonwinning pack", "evidence digest changed");
    store(&path, &old)?;
    result
}

fn faults(t: &Trial<'_>, r: &Value, pin: &str) -> Result<Vec<Value>> {
    let mut c = vec![];
    let f = |p: &str, l: &str, v: Value, w: &str| t.reject(&change(r, p, v)?, l, w);
    let b = |p: &str, l: &str, d: i64, w: &str| t.reject(&bump(r, p, d)?, l, w);
    let h = "/histories/0";
    let o = format!("{h}/opens/0");
    let p = format!("{o}/pairs/0");
    let i = format!("{h}/incidents/0");
    let (trial, lim) = ("wrong fence trial", "fence limits");
    let (src, sch) = ("fence source", "fence schedule");
    let (tim, obs) = ("fence timing", "fence observation");
    let (sw, ctr, inc) = ("fence sweep", "sector counter", "fence incident");
    let pinerr = "evidence digest changed";
    let z = json!("0".repeat(64));
    c.push(f("/schema", "schema", json!("other"), trial)?);
    let mut short = r.clone();
    let list = short["histories"]
        .as_array_mut()
        .ok_or("missing histories")?;
    list.truncate(1);
    c.push(t.reject(&short, "history count", trial)?);
    c.push(f("/limits/watches", "watches", json!(0), lim)?);
    c.push(f("/limits/queue", "queue", json!(0), lim)?);
    c.push(f(&format!("{h}/dense"), "dense", json!(true), src)?);
    c.push(f(&format!("{h}/root_sha256"), "root", z.clone(), src)?);
    c.push(f(&format!("{h}/copies"), "copies", json!(23), src)?);
    c.push(f(&format!("{o}/adaptive"), "adaptive", json!(true), sch)?);
    c.push(b(&format!("{o}/watches"), "watch coverage", -1, sch)?);
    let m = format!("{h}/opens/2/missing");
    c.push(f(&m, "mask", json!([0, 0]), sch)?);
    c.push(f(&format!("{p}/owner_first"), "order", json!(false), sch)?);
    c.push(f(&format!("{o}/walk_ns"), "open", json!(0), tim)?);
    c.push(f(&format!("{p}/walk/elapsed_ns"), "read", json!(0), tim)?);
    let op = format!("{p}/observations");
    c.push(f(&op, "observations", json!(0), obs)?);
    let ap = format!("{p}/walk/answers_sha256");
    c.push(f(&ap, "answer", z.clone(), sw)?);
    c.push(f(
        &format!("{p}/fenced/answers_sha256"),
        "owner answer",
        z.clone(),
        sw,
    )?);
    c.push(f(&format!("{p}/walk/width"), "width", json!(4096), sw)?);
    c.push(b(&format!("{p}/walk/charge/requests"), "charge", 1, sw)?);
    c.push(b(&format!("{p}/walk/prior_winners"), "earlier", 1, sw)?);
    let wb = format!("{p}/walk/before/task_bytes");
    let wa = format!("{p}/walk/after/task_bytes");
    let fb = format!("{p}/fenced/before/task_bytes");
    c.push(t.reject(&copy_field(r, &wb, &wa)?, "short task", ctr)?);
    c.push(t.reject(&copy_field(r, &fb, &wb)?, "rollback", ctr)?);
    c.push(f(&format!("{i}/status"), "status", json!("accepted"), inc)?);
    c.push(f(&format!("{i}/fault"), "order", json!("Unlink"), inc)?);
    let ib = format!("{i}/before");
    let (is, ir) = (format!("{i}/stale"), format!("{i}/restored"));
    c.push(t.reject(&copy_field(r, &ib, &is)?, "stale answered", inc)?);
    let ist = format!("{h}/incidents/1/stale");
    c.push(t.reject(&copy_field(r, &ist, &ir)?, "witness", inc)?);
    let rb = format!("{h}/incidents/10/checked_bytes");
    c.push(f(&rb, "renewal", json!(0), inc)?);
    let hh = format!("{i}/changed_sha256");
    c.push(f(&hh, "damaged hash", json!("0"), inc)?);
    c.push(f("/columns_sha256", "prior pin", z.clone(), pinerr)?);
    c.push(f("/binary_sha256", "binary pin", z, pinerr)?);
    let stale = change(r, "/qualification", json!("promoted"))?;
    let out = t.run(&serde_json::to_vec(&stale)?, pin)?;
    c.push(check(out, "stale pin", pinerr)?);
    Ok(c)
}

fn main() -> Result<()> {
    let args = env::args()
        .skip(1)
        .filter(|a| a != "--json")
        .collect::<Vec<_>>();
    let [checker, command, rest @ ..] = args.as_slice() else {
        return Err("expected CHECKER verify-fence FLAGS".into());
    };
    if command != "verify-fence" || !rest.len().is_multiple_of(2) {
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
    for required in ["--bin", "--columns", "--columns-bin"] {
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
    let mut cases = faults(&trial, &report, pin)?;
    cases.push(writable(&trial, &raw)?);
    cases.push(alias(&trial, &raw)?);
    cases.push(corrupt(&trial, &raw)?);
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
