//! Real process failure arm for prepared ordered decisions. Not a site claim.
use crate::{
    Result, encode, mkdir, ns, read,
    script::{self, History},
    sha, write,
};
use qoredb::{
    handoff::branches::{Action, Select},
    quorum::{Answer, Boundary, Config, Head, Leader, Preparation, Publication, Read},
};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::Local,
    view,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Read as _, Write as _},
    os::unix::process::ExitStatusExt,
    path::Path,
    process::{Child, ChildStdout, Command as Process, Stdio},
    sync::Arc,
    time::Instant,
};

mod cell;
mod checks;
mod net;
mod recover;
mod txs;
mod verify;
pub use verify::verify;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Phase {
    Prepared,
    Accepted,
    Applied,
}

impl Phase {
    pub fn boundary(self) -> Option<Boundary> {
        match self {
            Self::Prepared => None,
            Self::Accepted => Some(Boundary::Accepted),
            Self::Applied => Some(Boundary::Applied),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Accepted => "accepted",
            Self::Applied => "applied",
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Spec {
    pub config: Config,
    pub term: u64,
    pub arm: Preparation,
    pub phase: Phase,
    pub head: Head,
    pub observed: String,
}

#[derive(Clone)]
pub struct Context {
    pub config: Config,
    pub arm: Preparation,
    pub phase: Phase,
    pub choice: u8,
}

pub struct Reference {
    pub log: Vec<script::Outcome>,
    pub head: Head,
    pub digest: String,
    pub exams: Vec<String>,
}

pub fn arm_name(arm: Preparation) -> &'static str {
    match arm {
        Preparation::Log => "Log",
        Preparation::Span => "Span",
    }
}

fn emit(value: Value) {
    println!("{value}");
    let _ = io::stdout().flush();
}

fn caller_choice() -> Result<u8> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    match line.trim() {
        "0" => Ok(0),
        "1" => Ok(1),
        other => Err(format!("caller choice {other:?} is not 0 or 1")),
    }
}

fn private_text(log: &[script::Outcome]) -> Result<String> {
    let row = log.get(6).ok_or("prefix has no seventh position")?;
    if row.intent.request.base.branch != 2 {
        return Err("the seventh position is not on the private branch".into());
    }
    let Action::Update(writes) = &row.intent.request.action else {
        return Err("the seventh position is not an update".into());
    };
    let text = writes
        .iter()
        .find(|w| w.key == 0)
        .and_then(|w| w.edit.text())
        .map(String::from);
    text.ok_or_else(|| "the private observation is missing".into())
}

/// One independently generated prefix from the single closed genesis.
pub fn prefix(root: &Path, seal: &Seal, name: &str) -> Result<Reference> {
    let dir = root.join(name);
    mkdir(&dir)?;
    let db = dir.join("authority");
    backup::restore(&root.join("seed"), seal, &db)?;
    let mut local = Local::open(&db, seal.config, 2)?;
    if local.head() != &seal.head {
        return Err("restored genesis changed the authority".into());
    }
    let mut h = History::new(seal.config.domain);
    let mut exams = vec![];
    crate::run::before_loss(&mut local, &mut h, &mut exams)?;
    let head = local.head().clone();
    if head.slot != 8 || local.voters()?.len() != 3 {
        return Err("prefix did not close at slot eight on three voters".into());
    }
    drop(local);
    let mut digests = vec![];
    for exam in &exams {
        digests.push(sha(&encode(exam)?));
    }
    Ok(Reference {
        digest: sha(&encode(&h.log)?),
        log: h.log,
        head,
        exams: digests,
    })
}

pub fn child(dir: &Path) -> Result<Value> {
    let spec: Spec = read(&dir.join("spec.json"))?;
    let hook = spec.phase.boundary().map(|target| {
        let phase = spec.phase;
        let started = Instant::now();
        let hook: net::Hook = Arc::new(move |seen: Boundary| {
            if seen == target {
                emit(json!({"stage":phase.name(),"ns":ns(started)}));
                let _ = io::stdin().lock().read_line(&mut String::new());
                std::process::exit(2)
            }
        });
        hook
    });
    let net = net::Net::open(
        &dir.join("authority"),
        spec.config,
        &[0, 1, 2],
        Publication::Suffix,
        hook,
    )?;
    let mut leader = checked(Leader::elect(spec.config, spec.term, net.clone()))?;
    if leader.head() != &spec.head {
        return Err("the child opened a different prefix".into());
    }
    let v = view(&leader, 8, 2, Some(8))?;
    let request = Read::Point(v.clone(), 0, Select::Latest);
    let Answer::Point(point) = checked(leader.read(8, request))? else {
        return Err("the private branch did not serve a point".into());
    };
    let text = point
        .document
        .and_then(|d| d.edit.text().map(String::from))
        .ok_or("the private observation is missing")?;
    if text != spec.observed {
        return Err(format!(
            "observed {text:?} is not the recorded private result"
        ));
    }
    emit(
        json!({"stage":"observed","branch":2,"cut":v.cut.through,"key":0,
        "policy":v.policy,"commitment":v.cut.commitment,"text":text}),
    );
    let choice = caller_choice()?;
    let built = txs::build(&leader, choice, false)?;
    let prepared = checked(leader.prepare_ordered(spec.arm, &built.txs))?;
    let identity = prepared.identity().to_string();
    let deposits = prepared.deposits().to_vec();
    emit(
        json!({"stage":"prepared","identity":identity,"through":built.base.cut.through,
        "commitment":built.base.cut.commitment,"content":built.content,
        "deposits":deposits,"head":leader.head()}),
    );
    if spec.phase == Phase::Prepared {
        let _ = io::stdin().lock().read_line(&mut String::new());
        net.close();
        return Err("the prepared child was not killed".into());
    }
    let batch = checked(leader.decide_prepared(prepared))?;
    net.close();
    Err(format!(
        "the decided child reached the end without a boundary: {}",
        batch.outcomes.len()
    ))
}

pub fn run(dir: &Path) -> Result<Value> {
    let started = Instant::now();
    if dir.try_exists().map_err(|e| e.to_string())? {
        return Err("span fault needs a fresh evidence directory".into());
    }
    mkdir(dir)?;
    let seal = crate::run::genesis(dir)?;
    let reference = prefix(dir, &seal, "reference")?;
    let mut cells = vec![];
    for arm in [Preparation::Log, Preparation::Span] {
        for phase in [Phase::Prepared, Phase::Accepted, Phase::Applied] {
            for choice in [0u8, 1] {
                let report = match cell::execute(dir, &seal, &reference, arm, phase, choice) {
                    Ok(value) => value,
                    Err(error) => json!({"arm":arm,"choice":choice,"phase":phase,
                        "error":error,"checks":0,"failed":true}),
                };
                cells.push(report);
            }
        }
    }
    let base: Vec<Value> = cells.iter().map(|c| c["base"].clone()).collect();
    let base_shared = base.len() == 12 && base.windows(2).all(|pair| pair[0] == pair[1]);
    let checks: u64 = cells.iter().filter_map(|c| c["checks"].as_u64()).sum();
    let failed =
        cells.iter().filter(|c| c["failed"] == json!(true)).count() + usize::from(!base_shared);
    let cells_digest = sha(&encode(&cells)?);
    let report = json!({
        "schema":"qoredb-reference/span-fault/v1",
        "scope":"generated local process failure arm; not a site, durability or qualification claim",
        "plan_sha256":sha(include_bytes!("../../../docs/research/span-plan.json")),
        "protocol_sha256":sha(include_bytes!("../../../docs/research/span-protocol.md")),
        "qualification_evidence":false,
        "genesis":{"config":seal.config,"head":seal.head,"sha256":seal.sha256,"bytes":seal.bytes,
            "members":seal.members.iter().map(|m| json!({"name":m.name,"member":m.member,
                "voter":m.voter,"head":m.head})).collect::<Vec<_>>()},
        "prefix":{"head":reference.head,"digest":reference.digest,"exams":reference.exams,
            "positions":reference.log.len()},
        "cohort":{"ids":txs::IDS,"verdicts":txs::VERDICTS,"events":txs::EVENTS,
            "positions":txs::deliveries().iter().map(|d|d.0).collect::<Vec<_>>(),
            "first":txs::FIRST},
        "cells":cells,"cells_digest":cells_digest,
        "totals":{"cells":cells.len(),"kills":cells.iter().filter(|c|c["child"]["signal"]==9).count(),
            "recoveries":cells.iter().filter_map(|c|c["copies"].as_array()).flatten().filter(|c|c["recovery"]["error"].is_null()).count(),"checks":checks,
            "base_shared":base_shared,"failed_cells":failed,"ok":failed == 0,
            "elapsed_ns":ns(started)},
        "open":["one host and one filesystem, not independent media or sites",
            "generated workload, no representative history or promotion",
            "no power-loss durability, fleet cost or multi-PB capacity follows"],
    });
    write(&dir.join("report.json"), &report)?;
    if failed > 0 {
        return Err(format!(
            "{failed} cells failed; the serialized report is {}",
            dir.join("report.json").display()
        ));
    }
    Ok(
        json!({"sha256":sha(&encode(&report)?),"totals":report["totals"],"qualification_evidence":false}),
    )
}

pub(crate) fn stage(out: &mut BufReader<ChildStdout>, name: &str) -> Result<Value> {
    let mut line = String::new();
    let read = out.read_line(&mut line).map_err(|e| e.to_string())?;
    if read == 0 {
        return Err(format!("the child closed stdout before {name}"));
    }
    let value: Value = serde_json::from_str(line.trim())
        .map_err(|e| format!("child stage {name} is not JSON: {e}: {line:?}"))?;
    if value["stage"] != json!(name) {
        return Err(format!("child stage {name} reported {}", value["stage"]));
    }
    Ok(value)
}

pub(crate) fn kill(child: &mut Child, note: &mut String) -> Result<u64> {
    let killed = child.kill();
    let status = child.wait().map_err(|e| e.to_string())?;
    if let Some(mut stderr) = child.stderr.take() {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        *note = text;
    }
    if killed.is_err() || status.signal() != Some(9) {
        return Err(format!(
            "the child was not killed by SIGKILL: {status} {note}"
        ));
    }
    Ok(9)
}

pub(crate) fn spawn(dir: &Path) -> Result<Child> {
    Process::new(env::current_exe().map_err(|e| e.to_string())?)
        .arg("--span-interrupt")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())
}
