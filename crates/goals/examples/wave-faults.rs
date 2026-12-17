//! Re-pin altered copies of a generated trial. A stale digest is not a semantic rejection.
use qoredb_goals::{canonical::sha256_hex, order::wave};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::Path,
    process::{Command, Output},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

struct Trial<'a> {
    checker: &'a str,
    subject: &'a str,
    work: &'a Path,
}

impl Trial<'_> {
    fn run(&self, bytes: &[u8]) -> Result<Output> {
        fs::write(self.work.join("report.json"), bytes)?;
        Ok(Command::new(self.checker)
            .args(["verify-wave", "--bin", self.subject, "--work"])
            .arg(self.work)
            .args(["--sha256", &sha256_hex(bytes), "--json"])
            .output()?)
    }

    fn reject(&self, report: &Value, at: &str, why: &str) -> Result<Value> {
        let output = self.run(&serde_json::to_vec(report)?)?;
        let err = String::from_utf8(output.stderr)?;
        if output.status.code() != Some(1) || !output.stdout.is_empty() || !err.contains(why) {
            return Err(format!("unexpected verdict at {at}: {} {err}", output.status).into());
        }
        Ok(json!({"field":at,"rejection":err.trim()}))
    }
}

fn alter(value: &mut Value, path: &str) -> Result<()> {
    let field = value
        .pointer_mut(path)
        .ok_or_else(|| format!("missing field {path}"))?;
    *field = match field {
        Value::Bool(b) => json!(!*b),
        Value::Number(n) => json!(n.as_u64().ok_or("expected unsigned number")? ^ 1),
        Value::String(s) => json!(if s == "changed" { "other" } else { "changed" }),
        Value::Array(a) if !a.is_empty() => {
            a.pop();
            return Ok(());
        }
        _ => return Err(format!("no mutation at {path}").into()),
    };
    Ok(())
}

fn reports(trial: &Trial<'_>, report: &Value) -> Result<Vec<Value>> {
    let changes = [
        (0, "/case/repeat", "schedule"),
        (0, "/steps/0/members/0/pending", "frontier"),
        (1, "/views_sha256", "history"),
        (1, "/reopened_views_sha256", "history"),
        (2, "/live_retries_sha256", "history"),
        (2, "/retry/0/0/receipt/sequence", "history"),
        (2, "/reopened_head", "history"),
        (2, "/recovered/2", "history"),
        (2, "/cuts/9", "history"),
        (2, "/steps/0/tip", "selected head"),
        (2, "/steps/1/delivered", "subscription"),
        (2, "/steps/1/inputs_ns", "out of order"),
        (2, "/steps/1/members/1/installed", "frontier"),
        (2, "/steps/1/members/0/ledger_sequence", "frontier"),
        (2, "/steps/1/members/0/proof_through", "frontier"),
        (2, "/steps/2/members/0/carried", "frontier"),
        (2, "/steps/2/members/1/folds", "frontier"),
        (2, "/steps/2/members/1/vote_bytes", "frame binding"),
        (2, "/totals/0/owner_commits", "unfinished installation"),
        (2, "/totals/1/ledger_bytes", "serialized approval"),
        (2, "/totals/1/seals", "unfinished installation"),
        (2, "/totals/0/active_files/0/dir", "catalog inventory"),
        (2, "/copies/0/pin/commitment", "private root"),
        (2, "/copies/0/validated", "private root"),
        (2, "/copies/1/staged_positions", "private root"),
        (2, "/copies/2/file_bytes", "private root"),
        (2, "/copies/3/catalog_commits", "private root"),
        (2, "/copies/4/peak_bytes", "staged size"),
        (2, "/copies/5/install/0", "worker clock"),
        (2, "/copies/5/verify/0", "worker clock"),
        (4, "/steps/1/members/1/open_handles", "retirement"),
        (4, "/totals/1/retired", "retired handles"),
        (9, "/steps/1/decisions/0/verdict", "outcomes"),
        (14, "/steps/1/flushed_ns", "out of order"),
        (17, "/copies", "speculative work"),
        (17, "/copies/2/abandoned", "abandoned work"),
        (19, "/copies/5/owner_commits", "private root"),
        (19, "/totals/0/projection_growth", "paired history"),
    ];
    changes
        .into_iter()
        .map(|(i, path, why)| {
            let mut changed = report.clone();
            let at = format!("/samples/{i}{path}");
            alter(&mut changed, &at)?;
            trial.reject(&changed, &at, why)
        })
        .collect()
}

fn packet(wire: &mut Value, call: &str, ordinal: usize, path: &str) -> Result<()> {
    let mut count = 0;
    for e in wire.as_array_mut().ok_or("not a trace")? {
        let mut req: Value = serde_json::from_str(e["request"].as_str().ok_or("request")?)?;
        let c = &req["call"];
        if req["member"] != 0 || (c != call && c.get(call).is_none()) {
            continue;
        }
        count += 1;
        if count != ordinal {
            continue;
        }
        if let Some(p) = path.strip_prefix("request") {
            alter(&mut req, p)?;
            e["request"] = json!(req.to_string());
        } else if let Some(p) = path.strip_prefix("reply") {
            let mut reply: Value = serde_json::from_str(e["response"].as_str().ok_or("response")?)?;
            alter(&mut reply["value"]["Ok"], p)?;
            e["response"] = json!(reply.to_string());
        } else if path == "early" {
            e["start_ns"] = json!(0);
        } else if path == "/vote/draft" {
            e["vote"]["draft"] = json!([0, 1]);
        } else {
            alter(e, path)?;
        }
        return Ok(());
    }
    Err(format!("missing {call} {ordinal}").into())
}

fn traces(trial: &Trial<'_>, report: &Value) -> Result<Vec<Value>> {
    let changes = [
        (0, "Offer", 1, "request/call/Offer/1", "supplied inputs"),
        (0, "Offer", 1, "reply/Offered/1", "inline offer"),
        (0, "Publish", 1, "/probing/check/bindings", "lookup"),
        (0, "Publish", 1, "/vote/draft", "durable interval"),
        (
            2,
            "StageWaves",
            1,
            "request/call/StageWaves/1",
            "supplied inputs",
        ),
        (
            2,
            "StageWaves",
            1,
            "request/call/StageWaves/1/2/0/id",
            "supplied inputs",
        ),
        (2, "StageWaves", 1, "reply/Scheduled/1", "unbound train"),
        (2, "AwaitWave", 2, "request/call/AwaitWave/2", "ready cut"),
        (2, "AwaitWave", 2, "reply/Available/1", "ready cut"),
        (2, "VoteWave", 2, "early", "unordered"),
        (
            2,
            "VoteWave",
            2,
            "request/call/VoteWave/0/slot",
            "order or vote",
        ),
        (2, "VoteWave", 2, "request/call/VoteWave/2", "order or vote"),
        (2, "VoteWave", 3, "request/term", "packet envelope"),
        (
            2,
            "VoteWave",
            3,
            "reply/Certified/0/digest",
            "order or vote",
        ),
        (
            2,
            "VoteWave",
            3,
            "reply/Certified/1/reused/4",
            "order or vote",
        ),
        (2, "VoteWave", 2, "/cut/bound_bytes", "frame binding"),
        (2, "LearnRun", 1, "request/call/LearnRun/1/1", "activation"),
        (2, "LearnRun", 2, "reply/Closed/1/1/events", "activation"),
        (2, "LearnRun", 2, "/cut/checked_frames", "rehash charge"),
        (2, "LearnRun", 3, "/cut/checked_bytes", "rehash charge"),
        (2, "LearnRun", 3, "/cut/resolved", "resolution"),
        (
            2,
            "Inspect",
            3,
            "reply/Status/0/catalog/id",
            "unselected root",
        ),
        (
            2,
            "Inspect",
            4,
            "reply/Status/0/catalog/pin/through",
            "unselected root",
        ),
        (2, "Inspect", 4, "reply/Status/0/volumes/1/0", "membership"),
        (
            2,
            "Read",
            2,
            "request/call/Read/2/Follow/0/cut/group",
            "feed changed",
        ),
        (2, "Read", 2, "reply/Answer/Feed/items", "feed changed"),
        (9, "LearnRun", 2, "/probing/probes", "lookup"),
        (
            9,
            "VoteWave",
            2,
            "reply/Certified/1/outcomes/0/verdict",
            "order or vote",
        ),
        (14, "Observe", 1, "request/call/Observe/3", "late input"),
        (
            14,
            "Observe",
            2,
            "reply/Answer/Point/document/edit/Put",
            "late input",
        ),
        (
            14,
            "StageWaves",
            2,
            "request/call/StageWaves/1/0/0/base/cut/through",
            "supplied inputs",
        ),
        (
            19,
            "StageWaves",
            1,
            "request/call/StageWaves/1/1/3/writes/1/key",
            "supplied inputs",
        ),
    ];
    changes
        .into_iter()
        .map(|(i, call, n, path, why)| {
            let file = trial.work.join(format!("wave-{i:03}.json"));
            let raw = fs::read(&file)?;
            let mut wire = serde_json::from_slice(&raw)?;
            packet(&mut wire, call, n, path)?;
            let bytes = serde_json::to_vec(&wire)?;
            fs::write(&file, &bytes)?;
            let mut changed = report.clone();
            changed["samples"][i]["wire_sha256"] = json!(sha256_hex(&bytes));
            let label = format!("wave-{i:03}/{call}/{n}/{path}");
            let result = trial.reject(&changed, &label, why);
            fs::write(file, raw)?;
            result
        })
        .collect()
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [checker, subject, source, pin] = args.as_slice() else {
        return Err("expected CHECKER REFERENCE WAVE_DIR REPORT_SHA256".into());
    };
    let source = Path::new(source);
    let raw = fs::read(source.join("report.json"))?;
    if sha256_hex(&raw) != *pin {
        return Err("wrong original report digest".into());
    }
    let temp = tempfile::tempdir()?;
    let trial = Trial {
        checker,
        subject,
        work: temp.path(),
    };
    for i in 0..wave::schedule().len() {
        let file = format!("wave-{i:03}.json");
        fs::copy(source.join(&file), trial.work.join(file))?;
    }
    let original = trial.run(&raw)?;
    if !original.status.success() {
        return Err(String::from_utf8(original.stderr)?.into());
    }
    let report = serde_json::from_slice(&raw)?;
    let fields = reports(&trial, &report)?;
    let trace = traces(&trial, &report)?;
    let restored = trial.run(&raw)?;
    if !restored.status.success() || original.stdout != restored.stdout {
        return Err("restored receipt differs".into());
    }
    temp.close()?;
    println!(
        "{}",
        json!({"report_sha256":pin,"rejected":fields.len()+trace.len(),"report":fields,"trace":trace,"restored":true})
    );
    Ok(())
}
