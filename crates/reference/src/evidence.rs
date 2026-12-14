//! Verify the archived run against an external digest and a newly restored authority.
use crate::{
    PLAN, PROTOCOL, Result, encode, mixed,
    queries::{self, Exam},
    read, resources,
    run::ARMS,
    script::{self, History, Outcome},
    sha, write,
};
use qoredb::{RuleCompression, handoff::branches::Select};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::{Local, Service},
    mirror::Mirror,
    view,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

pub fn direct_retry(local: &mut Local, h: &History) -> Result<usize> {
    let head = local.head().clone();
    let mut n = 0;
    for slot in [6, 7, 8, 9, 10, 19, 20, 73, 79, 80] {
        let x = &h.log[slot - 1];
        let got = checked(local.service_mut().commit(&x.intent))?;
        if got != x.receipt || local.head() != &head {
            return Err("replayed request changed outcome".into());
        }
        n += 1;
    }
    Ok(n)
}

pub fn rebuild(root: &Path, leader: &Service, h: &History) -> Result<Value> {
    crate::mkdir(root)?;
    let mut verified = vec![];
    for b in 0..3 {
        let actor = script::actor(b);
        let now = view(leader, actor, b, None)?;
        let path = root.join(b.to_string());
        let m = Mirror::create(&path, leader, actor, &now, 2, &RuleCompression)?;
        m.verify(leader)?;
        drop(m);
        let m = Mirror::open(&path, leader, actor)?;
        for cut in [8, 9, 10, 19, 21, 24, 48, 73, 80] {
            let v = view(leader, actor, b, Some(cut))?;
            for sel in [
                Select::Latest,
                Select::Effective(20),
                Select::Oldest,
                script::exact(6),
            ] {
                for key in [0, 1, 8, 9, 31, 222] {
                    if m.point(leader, actor, &v, key, sel)?.document
                        != h.oracle.point(&v, key, sel)
                    {
                        return Err("reconstructed point differs".into());
                    }
                }
            }
            for q in [
                queries::query(Select::Effective(20), Some("red")),
                queries::query(Select::Latest, None),
                queries::query(Select::Latest, Some("red")),
                queries::query(Select::All, None),
            ] {
                if m.hits(leader, actor, &v, &q)? != h.oracle.page(&v, &q) {
                    return Err("reconstructed range or search differs".into());
                }
            }
        }
        verified.push(m.stats()?["deliveries"].clone());
    }
    Ok(json!({"deliveries":verified,"views":27,"points":648,"queries":108}))
}

fn number(x: &Value) -> Result<u64> {
    x.as_u64().ok_or("missing integer counter".into())
}
fn array(x: &Value) -> Result<&Vec<Value>> {
    x.as_array().ok_or("missing evidence array".into())
}

fn bills(work: &Value, h: &History) -> Result<Value> {
    let requests = array(&work["offers"])?;
    if requests.len() != script::GROUPS as usize || work["isolated_refused"] != true {
        return Err("bad arrivals".into());
    }
    let mut ack_times = vec![];
    let mut reads = vec![];
    let mut total = 0;
    let mut prior = 0;
    let mut max_lag = 24;
    let mut voter = [0u64; 3];
    for (i, row) in requests.iter().enumerate() {
        let due = i as u64 * mixed::PERIOD;
        let sent = number(&row["sent_ns"])?;
        let start = number(&row["start_ns"])?;
        let submit = number(&row["submit_ns"])?;
        let ack = number(&row["ack_ns"])?;
        let end = number(&row["checked_ns"])?;
        let first = 24 + 4 * i;
        let useful = h.log[first..first + 4]
            .iter()
            .map(Outcome::useful)
            .sum::<u64>();
        let lag = number(&row["copy_backlog"])?;
        if row["due_ns"] != due
            || row["offer"] != i
            || row["through"] != first + 4
            || row["accepted_bytes"] != useful
            || useful == 0
            || start < prior
            || number(&row["learner_at_ack"])?.checked_add(lag) != Some(first as u64 + 4)
            || ![due, sent, start, submit, ack, end].is_sorted()
            || number(&row["read_ns"])? > end - ack
        {
            return Err(format!("invalid mixed schedule row {i}"));
        }
        for (id, n) in voter.iter_mut().enumerate() {
            *n += number(&row["leader_ns"][id])?;
        }
        total += useful;
        prior = end;
        max_lag = max_lag.max(lag);
        ack_times.push(ack - due);
        reads.push(number(&row["read_ns"])?);
    }
    let span = number(&requests[requests.len() - 1]["ack_ns"])?.max(script::GROUPS * mixed::PERIOD);
    let drain = number(&work["drained_ns"])?;
    let rate = total * 1_000_000_000 / span;
    ack_times.sort_unstable();
    reads.sort_unstable();
    let timely = ack_times.iter().filter(|&&n| n <= mixed::DEADLINE).count() as u64;
    let p99 = ack_times[11];
    let admitted = timely == script::GROUPS && drain <= mixed::PERIOD * script::GROUPS;
    if work["timely"] != timely
        || work["rate_bps"] != rate
        || work["useful"] != total
        || work["p50_ns"] != ack_times[5]
        || work["p99_ns"] != p99
        || work["duration_ns"] != span
        || work["peak_backlog"] != max_lag
        || drain < prior
        || work["screen"] != admitted
    {
        return Err("unreconciled foreground billing".into());
    }
    let mut copied = 0;
    let mut bytes = 0;
    let transfers = array(&work["transfers"])?;
    for t in transfers {
        let w = &t["window"];
        let through = number(&w["through"]["slot"])?;
        if w["before"] != copied
            || !(copied + 1..=copied + 4).contains(&through)
            || through > number(&t["target"])?
            || number(&t["end_ns"])? > drain
            || number(&t["start_ns"])? > number(&t["end_ns"])?
        {
            return Err("uncovered transfer interval".into());
        }
        copied = through;
        bytes += number(&w["bytes"])?;
    }
    let concurrent = requests
        .iter()
        .filter(|r| {
            transfers.iter().any(|t| {
                t["start_ns"].as_u64() < r["ack_ns"].as_u64()
                    && r["start_ns"].as_u64() < t["end_ns"].as_u64()
            })
        })
        .count();
    if copied != 72
        || work["copied"] != copied
        || work["repair_bytes"] != bytes
        || work["overlapped_groups"] != concurrent
    {
        return Err("incomplete replacement".into());
    }
    let audit = array(&work["audit"])?;
    let mut peak = 0;
    for id in [1, 2] {
        let history: Vec<_> = audit.iter().filter(|v| v["member"] == id).collect();
        let last = history.last().ok_or("missing audit trail")?;
        if history.len() != 15
            || last["domain_slot"] != 72
            || last["progress"]["target"]["sequence"] != last["progress"]["audited_through"]
        {
            return Err("unclosed audit debt".into());
        }
        for v in history {
            if !v["progress"]["failure"].is_null() {
                return Err("ledger audit failed".into());
            }
            peak = peak.max(number(&v["progress"]["peak_lag"])?);
        }
    }
    Ok(
        json!({"groups":requests.len(),"positions":48,"useful":total,"rate_bps":rate,
        "drained_bps":total*1_000_000_000/drain.max(span),"timely":timely,"p50_ns":ack_times[5],
        "p99_ns":p99,"read_p99_ns":reads[11],"screen":admitted,"copy_bytes":bytes,
        "peak_backlog":max_lag,"overlapped_groups":concurrent,"audit_peak":peak,"service_ns":voter}),
    )
}

fn checks(name: &str, r: &Value, seed: &Seal, root: &Path) -> Result<Value> {
    let dir = root.join(name);
    let log: Vec<Outcome> = read(&dir.join("history.json"))?;
    let history = History::rebuild(seed.config.domain, &log)?;
    let exams: Vec<Exam> = read(&dir.join("exams.json"))?;
    let seal: Seal = read(&dir.join("seal.json"))?;
    if r["arm"] != name
        || seal.config.domain != seed.config.domain
        || seal.config.generation != 2
        || seal.config.placement != seed.config.placement
        || seal.head.slot != script::FINAL
        || seal.head.policy != 78
        || r["config"] != json!(seal.config)
        || r["head"] != json!(seal.head)
        || r["seal"] != seal.sha256
        || r["outcomes"] != sha(&encode(&log)?)
        || r["inventory"] != resources::inventory(&history)
        || r["results"] != sha(&encode(&exams)?)
        || exams.len() != 49
        || r["promoted_retries"] != 8
        || r["restored"]["certified"] != 8
        || r["restored"]["direct"] != 10
        || array(&r["refused"])?.len() != 10
    {
        return Err(format!(
            "inconsistent lineage, observations or verdicts: {name}"
        ));
    }
    let voters = array(&r["voters"])?;
    if voters.len() != 3
        || voters.iter().enumerate().any(|(i, v)| {
            v["snapshot"]["head"] != r["head"]
                || v["snapshot"]["member"] != i
                || v["publication"]["debt"] != 0
                || v["publication"]["durable"] != 80
        })
    {
        return Err("inconsistent published heads".into());
    }
    for (i, phase) in ["Accepted", "Applied"].iter().enumerate() {
        let claim = &r["losses"][i];
        if claim["position"] != 9 + i
            || claim["phase"] != *phase
            || claim["signal"] != 9
            || claim["recovered"]["slot"] != 9 + i
            || claim["receipt"] != json!(log[8 + i].receipt)
            || claim["changed_rejected"] != true
        {
            return Err("lost-ACK boundary not established".into());
        }
    }
    let mut frames = 0;
    let mut moves = 0;
    let mut packs = 0;
    for c in array(&r["projection"])? {
        for v in array(&c["retired"])?.iter().chain([&c["active"]]) {
            frames += number(&v["frame_bytes"])?;
            moves += number(&v["moves"])?;
            packs += number(&v["packs"])?;
        }
    }
    if name != "Native"
        && (array(&r["projection"])?.len() != 3
            || r["projection"][0]["active"]["format"] != 2
            || !array(&r["checks"])?.contains(&json!("pinned_resume"))
            || moves == 0
            || packs == 0)
    {
        return Err("renewal not exercised".into());
    }
    let mut decisions = 0;
    for phase in ["before", "shifted"] {
        let m = &r["policy"][phase];
        let count = number(&m["eligible"])?;
        if count != number(&m["attempted"])? + number(&m["withheld"])?
            || count != number(&m["inferred"])? + number(&m["rule_fallbacks"])?
            || m["failed_labels"] != 0
        {
            return Err("incomplete policy counters".into());
        }
        decisions += number(&m["inferred"])?;
    }
    if (decisions > 0) != (name == "Learned") || r["policy"]["rolled_back"] != (name == "Learned") {
        return Err("learned action or rollback missing".into());
    }
    let bill = bills(&read(&dir.join("mixed.json"))?, &history)?;
    Ok(
        json!({"arm":name,"mixed":bill,"projection_bytes":frames,"moves":moves,"packs":packs,"inferences":decisions,
        "backup_bytes":seal.bytes,"observations":exams.len(),"authority_bytes":r["resources"]["authority"]["allocated"]}),
    )
}

fn equivalence(reports: &[Value]) -> Result<String> {
    let first = reports.first().ok_or("no reference")?;
    let same = |r: &Value| -> Result<Value> {
        let trace: Vec<_> = array(&r["published_reads"])?
            .iter()
            .map(|x| json!([x["position"], x["through"], x["branch"], x["answers"]]))
            .collect();
        if trace.len() < 36 {
            return Err("short query transcript".into());
        }
        Ok(json!([
            r["config"],
            r["head"],
            r["inventory"],
            r["outcomes"],
            r["results"],
            r["observations"],
            r["subscriber"],
            trace
        ]))
    };
    let chain = same(first)?;
    for r in &reports[1..] {
        if same(r)? != chain {
            return Err(format!("{} diverged from the common history", r["arm"]));
        }
    }
    Ok(sha(&encode(&chain)?))
}

fn files(root: &Path) -> Result<BTreeMap<String, String>> {
    let mut hashes = BTreeMap::new();
    let common = [
        "seed.json",
        "model.json",
        "calibration.json",
        "train.jsonl",
        "heldout.jsonl",
    ];
    let local = [
        "seal.json",
        "history.json",
        "mixed.json",
        "arm.json",
        "exams.json",
        "interrupt-9.json",
        "interrupt-10.json",
        "subscriber.json",
    ];
    for name in common.into_iter().map(String::from).chain(
        ARMS.into_iter()
            .flat_map(|a| local.map(|f| format!("{a}/{f}"))),
    ) {
        let b = fs::read(root.join(&name)).map_err(|e| e.to_string())?;
        hashes.insert(name, sha(&b));
    }
    Ok(hashes)
}

fn summary(
    root: &Path,
    seed: &Seal,
    reports: &[Value],
    plan: String,
    protocol: String,
) -> Result<Value> {
    let gate = qoredb_goals::qoredb_gate();
    let checks: Vec<_> = gate.checks.iter().map(|c| &c.id).collect();
    let mut arms = vec![];
    for (&name, report) in ARMS.iter().zip(reports) {
        arms.push(self::checks(name, report, seed, root)?);
    }
    let calibration: Value = read(&root.join("calibration.json"))?;
    let hashes = files(root)?;
    if calibration["artifact_sha256"] != hashes["model.json"]
        || calibration["invalid_refused"] != true
        || calibration["train_sha256"] != hashes["train.jsonl"]
        || calibration["heldout_sha256"] != hashes["heldout.jsonl"]
    {
        return Err("unbound calibration".into());
    }
    Ok(
        json!({"schema":"qoredb-domain/evidence/v1","qualification_evidence":false,"plan_sha256":protocol,
        "profile_sha256":plan,"checks":checks,"history":equivalence(reports)?,"inventory":reports[0]["inventory"],
        "head":reports[0]["head"],"domain":seed.config.domain,"seed":seed.sha256,"arms":arms,
        "files":hashes,"measured":true,"representative":false}),
    )
}

pub fn publish(
    root: &Path,
    seed: &Seal,
    reports: &[Value],
    plan: String,
    protocol: String,
) -> Result<Value> {
    let evidence = summary(root, seed, reports, plan, protocol)?;
    write(&root.join("evidence.json"), &evidence)?;
    Ok(
        json!({"sha256":sha(&encode(&evidence)?),"history":evidence["history"],"arms":evidence["arms"],
        "qualification_evidence":false}),
    )
}

pub fn verify(root: &Path, expected: &str, scratch: &Path) -> Result<Value> {
    crate::joint::outside(root, scratch)?;
    let packet = root.join("evidence.json");
    let raw = fs::read(&packet).map_err(|e| e.to_string())?;
    if sha(&raw) != expected {
        return Err("changed evidence digest".into());
    }
    let supplied: Value = read(&packet)?;
    if supplied["files"] != json!(files(root)?) {
        return Err("bound evidence changed".into());
    }
    let seed: Seal = read(&root.join("seed.json"))?;
    let reports = ARMS
        .iter()
        .map(|s| read(&root.join(s).join("arm.json")))
        .collect::<Result<Vec<Value>>>()?;
    if supplied != summary(root, &seed, &reports, sha(PLAN), sha(PROTOCOL))? {
        return Err("independent reconciliation failed".into());
    }
    crate::mkdir(scratch)?;
    backup::verify(&root.join("seed"), &seed)?;
    let mut verified = vec![];
    for (name, r) in ARMS.into_iter().zip(&reports) {
        let dir = root.join(name);
        let seal: Seal = read(&dir.join("seal.json"))?;
        let out = scratch.join(name);
        backup::restore(&dir.join("backup"), &seal, &out)?;
        let log: Vec<Outcome> = read(&dir.join("history.json"))?;
        let history = History::rebuild(seal.config.domain, &log)?;
        let mut check = Local::open(&out, seal.config, 4)?;
        if check.head() != &seal.head {
            return Err("restored head differs".into());
        }
        let retry = direct_retry(&mut check, &history)?;
        let exams = queries::restored(check.service(), &history)?;
        if exams != read::<Vec<Exam>>(&dir.join("exams.json"))?
            || retry != 10
            || rebuild(
                &scratch.join(format!("{name}-rebuilt")),
                check.service(),
                &history,
            )? != r["restored"]["regenerated"]
        {
            return Err("reopened service does not reproduce the evidence".into());
        }
        let repair = crate::joint::challenge(&dir, scratch, name, check.service(), &history, r)?;
        let service = crate::joint::screen(&dir, &seal, r, &supplied, expected)?;
        write(&scratch.join(format!("{name}-screen.json")), &service)?;
        verified.push(json!({"name":name,"positions":history.log.len(),"exams":exams.len(),
            "retry":retry,"seal":seal.sha256,"screen_sha256":sha(&encode(&service)?),"index_loss":repair}));
    }
    Ok(
        json!({"ok":true,"sha256":expected,"history":supplied["history"],"restored":verified,"qualification_evidence":false}),
    )
}
