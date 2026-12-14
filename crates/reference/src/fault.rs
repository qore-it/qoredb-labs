use crate::{
    ns, read,
    script::{self, History},
    write,
};
use qoredb::{
    handoff::branches::Error,
    quorum::{Boundary, Command, Config, Failure},
};
use qoredb_reference::{Result, checked, local::Local};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, BufReader, Write},
    os::unix::process::ExitStatusExt,
    path::Path,
    process::{Command as Child, Stdio},
    sync::Arc,
    time::Instant,
};

#[derive(Serialize, Deserialize)]
struct Interrupt {
    config: Config,
    term: u64,
    phase: Boundary,
    intent: Command,
}

pub fn child(dir: &Path) -> Result<Value> {
    let mut stdin = io::stdin().lock();
    let mut text = String::new();
    stdin.read_line(&mut text).map_err(|e| e.to_string())?;
    let slot = text.trim().parse::<u64>().map_err(|e| e.to_string())?;
    if !matches!(slot, 9 | 10) {
        return Err("unsupported boundary".into());
    }
    drop(stdin);
    let spec: Interrupt = read(&dir.join(format!("interrupt-{slot}.json")))?;
    let target = spec.phase;
    let hook = Arc::new(move |observed: Boundary| {
        if observed == target {
            println!("{observed:?} {slot}");
            io::stdout().flush().unwrap();
            let _ = io::stdin().read_line(&mut String::new());
            std::process::exit(2)
        }
    });
    let mut local =
        Local::with_boundary(&dir.join("authority"), spec.config, spec.term, Some(hook))?;
    if local.head().slot + 1 != slot || spec.intent != script::command(local.service(), slot)? {
        return Err("unexpected interrupt intent".into());
    }
    checked(local.service_mut().commit(&spec.intent))?;
    Err("did not reach publication boundary".into())
}

fn stop(dir: &Path, slot: u64, phase: Boundary) -> Result<()> {
    let mut child = Child::new(env::current_exe().map_err(|e| e.to_string())?)
        .arg("--interrupt")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    writeln!(
        child.stdin.as_mut().ok_or("missing child control")?,
        "{slot}"
    )
    .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("missing pipe")?)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    let killed = child.kill();
    let status = child.wait().map_err(|e| e.to_string())?;
    if line.trim() != format!("{phase:?} {slot}") || killed.is_err() || status.signal() != Some(9) {
        return Err(format!(
            "child failed to reach {phase:?}: {line} ({status})"
        ));
    }
    Ok(())
}

pub fn interrupt(dir: &Path, mut local: Local, h: &mut History) -> Result<(Local, Vec<Value>)> {
    let mut jobs = vec![];
    for (slot, phase, term) in [(9, Boundary::Accepted, 3), (10, Boundary::Applied, 5)] {
        let intent = script::command(local.service(), slot)?;
        let config = local.config();
        let spec = Interrupt {
            config,
            term,
            phase,
            intent: intent.clone(),
        };
        let voters = local.voters()?;
        let network = local.traffic()?;
        drop(local);
        write(&dir.join(format!("interrupt-{slot}.json")), &spec)?;
        let before = Instant::now();
        stop(dir, slot, phase)?;
        let kill_ns = ns(before);
        let reopen = Instant::now();
        local = Local::open(&dir.join("authority"), config, term + 1)?;
        let recovery_ns = ns(reopen);
        let recovered = local.head().clone();
        if recovered.slot != slot {
            return Err("retry would be a new proposal".into());
        }
        let receipt = checked(local.service_mut().commit(&intent))?;
        h.add(script::Outcome {
            receipt,
            intent: intent.clone(),
            verdict: None,
        })?;
        let mut bad = intent;
        bad.request.action = script::command(local.service(), if slot == 9 { 8 } else { 9 })?
            .request
            .action;
        let mismatch = local.service_mut().commit(&bad);
        if mismatch != Err(Failure::Rejected(Error::Mismatch)) || local.head() != &recovered {
            return Err(format!("incorrect lost-response retry: {mismatch:?}"));
        }
        jobs.push(
            json!({"position":slot,"phase":phase,"signal":9,"receipt":receipt,"recovered":recovered,
            "prior_voters":voters,"prior_network":network,"changed_rejected":true,
            "recovery_ns":recovery_ns,"child_ns":kill_ns}),
        );
    }
    Ok((local, jobs))
}
