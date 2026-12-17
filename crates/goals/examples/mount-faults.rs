//! Re-pin altered mount traces and physical files on a disposable copy.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Trial<'a> {
    dir: &'a Path,
    checker: &'a str,
    flags: [&'a str; 10],
}

impl Trial<'_> {
    fn check(&self, raw: &[u8]) -> Result<Output> {
        fs::write(self.dir.join("report.json"), raw)?;
        Ok(Command::new(self.checker)
            .args(["verify-mount", "--work"])
            .arg(self.dir)
            .args(["--sha256", &sha256_hex(raw), "--json"])
            .args(self.flags)
            .output()?)
    }
    fn reject(&self, r: &Value, label: &str, reason: &str) -> Result<Value> {
        let out = self.check(&serde_json::to_vec(r)?)?;
        let why = String::from_utf8(out.stderr)?;
        if out.status.code() != Some(1) || !out.stdout.is_empty() || !why.contains(reason) {
            return Err(format!("unexpected verdict {label}: {} {why}", out.status).into());
        }
        Ok(json!({"fault":label,"error":why.trim()}))
    }
}

fn scratch(source: &Path, target: &Path) -> Result<()> {
    for shape in ["Open", "Guarded", "Reply", "Abandon"] {
        for k in 1..=4 {
            let name = format!("{shape}-{k}");
            let from = source.join(&name);
            let to = target.join(&name);
            if !from.symlink_metadata()?.is_dir() {
                return Err("redirected case".into());
            }
            fs::create_dir(&to)?;
            for (ext, n) in [("pack", k + 2), ("root", 3)] {
                for i in 0..n {
                    let name = format!("{i}.{ext}");
                    let file = from.join(&name);
                    let meta = file.symlink_metadata()?;
                    if !meta.is_file() || meta.len() > 98304 {
                        return Err("wrong trial file".into());
                    }
                    fs::copy(file, to.join(name))?;
                }
            }
        }
    }
    Ok(())
}

fn change(report: &Value, path: &str, new: Value) -> Result<Value> {
    let mut altered = report.clone();
    let v = altered
        .pointer_mut(path)
        .ok_or_else(|| format!("no field {path}"))?;
    if *v == new {
        return Err(format!("no mutation {path}").into());
    }
    *v = new;
    Ok(altered)
}

fn fields(trial: &Trial<'_>, original: &Value) -> Result<Vec<Value>> {
    let mut tests = vec![];
    for (path, new, error) in [
        ("/qualification", json!("qualified"), "invalid mount study"),
        ("/binary_sha256", json!("0".repeat(64)), "digest changed"),
        ("/file_sha256", json!("0".repeat(64)), "digest changed"),
        ("/layouts/0/epoch", json!(8), "generation"),
        ("/layouts/1/k", json!(4), "schedule"),
        ("/layouts/1/shape", json!("Reply"), "schedule"),
        ("/layouts/5/install_ns", json!(0), "installation"),
        ("/layouts/7/build_ns", json!(0), "construction"),
        ("/layouts/2/cases", json!([]), "missing case"),
        ("/layouts/3/cases/1/live", json!(15), "loss mask"),
        (
            "/layouts/3/cases/1/readers",
            original["layouts"][3]["cases"][15]["readers"].clone(),
            "admission",
        ),
        ("/layouts/3/cases/15/readers", json!([]), "admission"),
        (
            "/layouts/4/cases/1/owner_bytes",
            json!(0),
            "verification charge",
        ),
        (
            "/layouts/4/cases/1/owner_ns",
            json!(0),
            "verification charge",
        ),
        (
            "/layouts/6/cases/7/readers/0/root_role",
            json!(2),
            "surviving root",
        ),
        (
            "/layouts/8/cases/1/readers/1/mount_ns",
            json!(0),
            "reader timing",
        ),
        (
            "/layouts/8/cases/1/readers/0/audit_ns",
            json!(0),
            "reader timing",
        ),
        (
            "/layouts/9/cases/3/readers/0/retry_sha256",
            json!("other"),
            "retry",
        ),
        (
            "/layouts/9/cases/3/readers/1/point_sha256",
            json!("other"),
            "observation",
        ),
        (
            "/layouts/9/cases/3/readers/1/cuts_sha256",
            json!("other"),
            "history",
        ),
        (
            "/layouts/9/cases/3/readers/0/point/pages",
            json!(0),
            "holder reads",
        ),
        (
            "/layouts/9/cases/12/readers/1/feed/decoded",
            json!(0),
            "holder reads",
        ),
        (
            "/layouts/11/cases/15/readers/0/audit/physical",
            json!(0),
            "holder reads",
        ),
        (
            "/layouts/13/cases/3/readers/0/retry/roles/0",
            json!(0),
            "holder reads",
        ),
    ] {
        tests.push(trial.reject(&change(original, path, new)?, path, error)?);
    }
    Ok(tests)
}

fn physical(trial: &Trial<'_>, original: &Value) -> Result<Vec<Value>> {
    let mut tests = vec![];
    for (name, start, field, why) in [
        (
            "Open-1/0.root",
            8,
            "/layouts/0/root_sha256",
            "untrusted directory",
        ),
        (
            "Guarded-2/1.root",
            1024,
            "/layouts/5/root_sha256",
            "untrusted directory",
        ),
        (
            "Reply-4/2.root",
            4095,
            "/layouts/11/root_sha256",
            "untrusted directory",
        ),
        (
            "Open-1/2.pack",
            0,
            "/layouts/0/packs/2",
            "indexed outcome bytes",
        ),
        (
            "Open-2/0.pack",
            4096,
            "/layouts/1/packs/0",
            "indexed outcome bytes",
        ),
        (
            "Guarded-3/4.pack",
            2048,
            "/layouts/6/packs/4",
            "indexed outcome bytes",
        ),
        (
            "Reply-4/5.pack",
            4096,
            "/layouts/11/packs/5",
            "indexed outcome bytes",
        ),
        (
            "Abandon-4/3.pack",
            8191,
            "/layouts/15/packs/3",
            "indexed outcome bytes",
        ),
    ] {
        let path = trial.dir.join(name);
        let saved = fs::read(&path)?;
        let mut bytes = saved.clone();
        bytes[start] ^= 1;
        fs::write(&path, &bytes)?;
        let altered = change(original, field, json!(sha256_hex(&bytes)))?;
        tests.push(trial.reject(&altered, name, why)?);
        fs::write(path, saved)?;
    }
    for (first, other) in [
        ("Open-1/0.pack", "Open-1/1.pack"),
        ("Reply-2/0.root", "Reply-2/2.root"),
    ] {
        let path = trial.dir.join(other);
        let saved = fs::read(&path)?;
        fs::remove_file(&path)?;
        fs::hard_link(trial.dir.join(first), &path)?;
        tests.push(trial.reject(original, other, "aliased measurement")?);
        fs::remove_file(&path)?;
        fs::write(path, saved)?;
    }
    Ok(tests)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [checker, runner, source, pin, file, previous, wave, prior] = args.as_slice() else {
        return Err(
            "expected CHECKER RUNNER TRIAL SHA256 FILE_DIR FILE_REFERENCE WAVE_DIR WAVE_REFERENCE"
                .into(),
        );
    };
    let source = Path::new(source);
    let raw = fs::read(source.join("report.json"))?;
    if sha256_hex(&raw) != *pin {
        return Err("different report".into());
    }
    let temp = tempfile::tempdir()?;
    let trial = Trial {
        dir: temp.path(),
        checker,
        flags: [
            "--bin",
            runner,
            "--file",
            file,
            "--file-bin",
            previous,
            "--wave",
            wave,
            "--wave-bin",
            prior,
        ],
    };
    scratch(source, trial.dir)?;
    let out = trial.check(&raw)?;
    if !out.status.success() {
        return Err(String::from_utf8(out.stderr)?.into());
    }
    let report = serde_json::from_slice(&raw)?;
    let fields = fields(&trial, &report)?;
    let files = physical(&trial, &report)?;
    let restore = trial.check(&raw)?;
    if !restore.status.success() || restore.stdout != out.stdout {
        return Err("changed receipt on restore".into());
    }
    temp.close()?;
    println!(
        "{}",
        json!({"report_sha256":pin,"restored":true,"rejected":fields.len()+files.len(),"fields":fields,"files":files})
    );
    Ok(())
}
