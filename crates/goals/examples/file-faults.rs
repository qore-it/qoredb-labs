//! Negative controls on private evidence copies, not on the measured files.
use qoredb_goals::canonical::sha256_hex;
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Trial<'a> {
    checker: &'a str,
    runner: &'a str,
    wave: &'a str,
    previous: &'a str,
    work: &'a Path,
}

impl Trial<'_> {
    fn check(&self, bytes: &[u8]) -> Result<Output> {
        fs::write(self.work.join("report.json"), bytes)?;
        Ok(Command::new(self.checker)
            .args(["verify-file", "--bin", self.runner, "--work"])
            .arg(self.work)
            .args([
                "--sha256",
                &sha256_hex(bytes),
                "--wave",
                self.wave,
                "--wave-bin",
                self.previous,
            ])
            .arg("--json")
            .output()?)
    }

    fn reject(&self, report: &Value, label: &str, needle: &str) -> Result<Value> {
        let answer = self.check(&serde_json::to_vec(report)?)?;
        let error = String::from_utf8(answer.stderr)?;
        if answer.status.code() != Some(1) || !answer.stdout.is_empty() || !error.contains(needle) {
            return Err(format!("wrong verdict for {label}: {} {error}", answer.status).into());
        }
        Ok(json!({"changed":label,"error":error.trim()}))
    }
}

fn copy_one(from: &Path, to: &Path, name: &str) -> Result<()> {
    let source = from.join(name);
    let meta = source.symlink_metadata()?;
    if !meta.is_file() || meta.len() > 98304 {
        return Err("unexpected file".into());
    }
    fs::copy(source, to.join(name))?;
    Ok(())
}

fn clone_inputs(source: &Path, work: &Path) -> Result<()> {
    for (kind, count, files) in [
        ("pair", 256, ["0.run", "1.run"]),
        ("gap", 198, ["before", "after"]),
    ] {
        for i in 0..count {
            let dir = format!("{kind}-{i:03}");
            let from = source.join(&dir);
            if !from.symlink_metadata()?.is_dir() {
                return Err("redirected evidence".into());
            }
            let to = work.join(&dir);
            fs::create_dir(&to)?;
            for f in files {
                copy_one(&from, &to, f)?;
            }
        }
    }
    for name in ["Open", "Guarded", "Reply", "Abandon"] {
        copy_one(source, work, &format!("donor-{name}"))?;
    }
    Ok(())
}

fn alter(report: &Value, field: &str, replacement: Value) -> Result<Value> {
    let mut changed = report.clone();
    let target = changed
        .pointer_mut(field)
        .ok_or_else(|| format!("unknown path {field}"))?;
    if *target == replacement {
        return Err(format!("ineffective injection at {field}").into());
    }
    *target = replacement;
    Ok(changed)
}

fn fields(trial: &Trial<'_>, report: &Value) -> Result<Vec<Value>> {
    let mut results = vec![];
    for (field, value, why) in [
        ("/qualification", json!("passed"), "invalid file study"),
        ("/wave_sha256", json!("0".repeat(64)), "digest changed"),
        ("/binary_sha256", json!("0".repeat(64)), "digest changed"),
        (
            "/domain/0",
            json!(report["domain"][0].as_u64().unwrap() ^ 1),
            "changed domain",
        ),
        ("/samples/0/case/repeat", json!(1), "schedule"),
        ("/samples/0/timing/setup_ns", json!(0), "setup clock"),
        ("/samples/0/timing/readback_ns", json!(0), "readback clock"),
        (
            "/samples/0/timing/rounds/0/body",
            report["samples"][1]["timing"]["rounds"][0]["body"].clone(),
            "joint layout",
        ),
        (
            "/samples/0/timing/rounds/0/cut/0/member",
            json!(1),
            "member label",
        ),
        (
            "/samples/0/timing/rounds/0/cut/0/returned_ns",
            report["samples"][0]["timing"]["rounds"][0]["cut"][0]["finish_ns"].clone(),
            "separate sync",
        ),
        (
            "/samples/0/timing/rounds/1/begin_ns",
            report["samples"][0]["timing"]["rounds"][0]["begin_ns"].clone(),
            "earlier done",
        ),
        (
            "/samples/1/timing/rounds/1/body",
            Value::Null,
            "missing body",
        ),
        (
            "/samples/1/timing/rounds/0/cut/0/start_ns",
            report["samples"][1]["timing"]["rounds"][0]["begin_ns"].clone(),
            "before both",
        ),
        (
            "/samples/2/timing/rounds/0/cut/1/returned_ns",
            report["samples"][2]["timing"]["rounds"][0]["cut"][1]["start_ns"].clone(),
            "write return",
        ),
        (
            "/samples/2/timing/rounds/0/done_ns",
            json!(u64::MAX),
            "absolute bounds",
        ),
        ("/samples/4/reads/1/verify_ns", json!(0), "timing"),
        (
            "/samples/4/reads/1/facts/cuts/11",
            json!("other"),
            "changed hit",
        ),
        (
            "/samples/8/reads/0/facts/point_sha256",
            json!("other"),
            "changed hit",
        ),
        (
            "/samples/8/reads/1/facts/retry_sha256",
            json!("other"),
            "changed hit",
        ),
        ("/samples/12/reads/0/facts/bytes", json!(0), "read bill"),
        (
            "/samples/12/reads/1/facts/feed_bytes",
            json!(0),
            "read bill",
        ),
        (
            "/samples/12/reads/0/facts/point_bytes",
            json!(0),
            "read bill",
        ),
        (
            "/samples/12/reads/1/facts/retry_bytes",
            json!(0),
            "read bill",
        ),
        (
            "/samples/12/reads/0/facts/changed_refusals",
            json!(0),
            "read bill",
        ),
        ("/faults/0/positions", json!(0), "coverage decision"),
        ("/faults/0/transferred", json!(0), "coverage decision"),
        ("/faults/1/restored", json!(true), "coverage decision"),
        ("/faults/2/missing", json!(4), "coverage decision"),
        ("/faults/3/pending", json!(8), "coverage decision"),
        (
            "/faults/4/damaged_sha256",
            json!("other"),
            "coverage decision",
        ),
    ] {
        results.push(trial.reject(&alter(report, field, value)?, field, why)?);
    }
    Ok(results)
}

fn files(trial: &Trial<'_>, report: &Value) -> Result<Vec<Value>> {
    let mut results = vec![];
    for (f, offset, pointer) in [
        ("pair-000/0.run", 0, "/samples/0/reads/0/facts/file_sha256"),
        (
            "pair-001/1.run",
            4096,
            "/samples/1/reads/1/facts/file_sha256",
        ),
        (
            "pair-004/0.run",
            65535,
            "/samples/4/reads/0/facts/file_sha256",
        ),
        (
            "pair-008/1.run",
            49152,
            "/samples/8/reads/1/facts/file_sha256",
        ),
        ("gap-000/after", 0, "/faults/0/final_sha256"),
        ("gap-001/after", 0, "/faults/1/final_sha256"),
        ("gap-129/after", 4096, "/faults/129/final_sha256"),
    ] {
        let path = trial.work.join(f);
        let old = fs::read(&path)?;
        let mut damage = old.clone();
        damage[offset] ^= 1;
        fs::write(&path, &damage)?;
        let changed = alter(report, pointer, json!(sha256_hex(&damage)))?;
        let why = if f.starts_with("pair") {
            "read bill"
        } else {
            "indexed outcome bytes"
        };
        results.push(trial.reject(&changed, f, why)?);
        fs::write(path, old)?;
    }
    let path = trial.work.join("pair-000/1.run");
    let old = fs::read(&path)?;
    fs::remove_file(&path)?;
    fs::hard_link(trial.work.join("pair-000/0.run"), &path)?;
    results.push(trial.reject(report, "duplicate member inode", "aliased measurement file")?);
    fs::remove_file(&path)?;
    fs::write(&path, old)?;
    Ok(results)
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [checker, runner, source, pin, wave, previous] = args.as_slice() else {
        return Err("expected CHECKER RUNNER TRIAL SHA256 WAVE_DIR WAVE_RUNNER".into());
    };
    let source = Path::new(source);
    let raw = fs::read(source.join("report.json"))?;
    if sha256_hex(&raw) != *pin {
        return Err("wrong source digest".into());
    }
    let temp = tempfile::tempdir()?;
    let trial = Trial {
        checker,
        runner,
        wave,
        previous,
        work: temp.path(),
    };
    clone_inputs(source, trial.work)?;
    let original = trial.check(&raw)?;
    if !original.status.success() {
        return Err(String::from_utf8(original.stderr)?.into());
    }
    let report = serde_json::from_slice(&raw)?;
    let fields = fields(&trial, &report)?;
    let files = files(&trial, &report)?;
    let after = trial.check(&raw)?;
    if !after.status.success() || after.stdout != original.stdout {
        return Err("altered receipt after restore".into());
    }
    temp.close()?;
    println!(
        "{}",
        json!({"report_sha256":pin,"restored":true,"rejected":files.len()+fields.len(),"files":files,"fields":fields})
    );
    Ok(())
}
