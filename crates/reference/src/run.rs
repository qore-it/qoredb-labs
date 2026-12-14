use crate::{
    PLAN, PROTOCOL, Result, encode, evidence, fault, mixed, mkdir, ns,
    policy::{self, Policy},
    queries::{self, Exam, Pinned},
    resources::{self, Footprint, Resource},
    routes::Routes,
    script::{self, History, actor},
    sha, write,
};
use qoredb::{
    handoff::branches::{Edit, Select},
    quorum::{Mode, Read, Replica, Transaction},
};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::Local,
    view,
};
use serde_json::{Value, json};
use std::{path::Path, sync::Arc, time::Instant};

pub const ARMS: [&str; 3] = ["Native", "Renewable", "Learned"];

pub(crate) fn genesis(root: &Path) -> Result<Seal> {
    let db = root.join("genesis");
    let local = Local::create(&db, [10, 20, 30])?;
    let head = local.head().clone();
    let config = local.config();
    if head.slot != 0 || local.voters()?.len() != 3 {
        return Err("wrong genesis".into());
    }
    drop(local);
    let package = root.join("seed");
    let seal = backup::capture(&db, config, &head, &package)?;
    backup::verify(&package, &seal)?;
    write(&root.join("seed.json"), &seal)?;
    Ok(seal)
}

fn compare_all(local: &Local, h: &History, routes: &mut Routes) -> Result<()> {
    let l = local.service();
    let elapsed = routes.maintain(l, &[0, 1, 2])?;
    for branch in 0..3 {
        let v = view(l, actor(branch), branch, None)?;
        routes.compare(l, h, &v, if branch == 0 { elapsed } else { 0 })?;
    }
    Ok(())
}

pub(crate) fn before_loss(local: &mut Local, h: &mut History, exams: &mut Vec<Exam>) -> Result<()> {
    for slot in 1..=8 {
        h.direct(local.service_mut(), slot)?;
    }
    for (b, s) in [(0, 2), (0, 8), (1, 8), (2, 8)] {
        exams.push(queries::audit(local.service(), h, b, s)?);
    }
    if view(local.service(), 7, 2, None).is_ok() || view(local.service(), 8, 1, None).is_ok() {
        return Err("private branch exposed to a sibling".into());
    }
    Ok(())
}

pub(crate) fn interactive(
    local: &mut Local,
    h: &mut History,
    exams: &mut Vec<Exam>,
) -> Result<Vec<Vec<Transaction>>> {
    for at in [9, 10] {
        exams.push(queries::audit(local.service(), h, 0, at)?);
    }
    let mut retry = vec![];
    for start in [11, 15] {
        retry.push(script::group(h, local.service_mut(), start)?);
        for cut in start..start + 4 {
            exams.push(queries::audit(local.service(), h, 0, cut)?);
        }
    }
    for slot in 19..=24 {
        h.direct(local.service_mut(), slot)?;
        let b = u32::from(slot < 21);
        exams.push(queries::audit(local.service(), h, b, slot)?);
    }
    let mut scores = vec![];
    for cut in [22, 23] {
        let at = view(local.service(), 0, 0, Some(cut))?;
        let q = queries::query(Select::Latest, Some("red"));
        let hits = queries::native(local.service(), &at, &q, None)?.0;
        let one = hits
            .iter()
            .find(|v| v.doc.key == 0)
            .ok_or("ranking witness missing")?;
        scores.push((one.doc.id, one.score.clone()));
    }
    if scores[0].0 != scores[1].0 || scores[0].1 == scores[1].1 {
        return Err("nonmatching insertion did not change corpus statistics".into());
    }
    Ok(retry)
}

pub(crate) fn retries(
    local: &mut Local,
    h: &History,
    groups: &[Vec<Transaction>],
) -> Result<usize> {
    let head = local.head().clone();
    let mut count = 0;
    for tx in groups {
        let replay = checked(local.service_mut().certify(Mode::Ordered, tx))?;
        if replay.reused != [true; 4] || replay.outcomes.len() != tx.len() {
            return Err("certified outcome not replayed".into());
        }
        for (intent, result) in tx.iter().zip(replay.outcomes) {
            let stored = h
                .log
                .iter()
                .find(|v| v.intent.request.id == intent.id())
                .ok_or("unrecorded intent")?;
            if Some(result.verdict) != stored.verdict || result.receipt != stored.receipt {
                return Err("retry differs from pre-replacement verdict".into());
            }
            count += 1;
        }
    }
    if local.head() != &head {
        return Err("retry advanced authority".into());
    }
    Ok(count)
}

fn policy_changes(
    local: &mut Local,
    h: &mut History,
    routes: &mut Routes,
    exams: &mut Vec<Exam>,
) -> Result<()> {
    let old = view(local.service(), 0, 0, None)?;
    let fork = view(local.service(), 7, 1, None)?;
    h.direct(local.service_mut(), 74)?;
    queries::refused(local.service(), &old)?;
    routes.hold_policy(local.service(), 0)?;
    queries::check_exclusion(local.service(), 9, Edit::Denied)?;
    let current = local.service();
    let at = view(current, 0, 0, Some(24))?;
    let n = routes.maintain(current, &[0])?;
    routes.compare(current, h, &at, n)?;
    exams.push(queries::audit(current, h, 0, 24)?);
    h.direct(local.service_mut(), 75)?;
    queries::refused(local.service(), &fork)?;
    routes.hold_policy(local.service(), 1)?;
    if view(local.service(), 7, 1, None).is_ok() {
        return Err("blocked owner admitted".into());
    }
    h.direct(local.service_mut(), 76)?;
    exams.push(queries::audit(local.service(), h, 1, 76)?);
    h.direct(local.service_mut(), 77)?;
    exams.push(queries::audit(local.service(), h, 0, 24)?);
    h.direct(local.service_mut(), 78)?;
    queries::check_exclusion(local.service(), 31, Edit::Erased)?;
    let mut rejected = script::command(local.service(), 24)?;
    rejected.request.base = view(local.service(), 0, 0, None)?;
    rejected.request.id = 999999;
    let result = local.service_mut().commit(&rejected);
    if result
        != Err(qoredb::quorum::Failure::Rejected(
            qoredb::handoff::branches::Error::Erased,
        ))
        || local.head().slot != 78
    {
        return Err(format!("erasure fence failed: {result:?}"));
    }
    compare_all(local, h, routes)?;
    for slot in 79..=80 {
        h.direct(local.service_mut(), slot)?;
    }
    compare_all(local, h, routes)?;
    Ok(())
}

fn reopen(
    dir: &Path,
    seal: &Seal,
    h: &History,
    retry: &[Vec<Transaction>],
    expected: &[Exam],
) -> Result<Value> {
    let clock = Instant::now();
    let root = dir.join("restored");
    backup::restore(&dir.join("backup"), seal, &root)?;
    let restore_ns = ns(clock);
    let mut local = Local::open(&root, seal.config, 3)?;
    if local.head() != &seal.head {
        return Err("restore changed authority".into());
    }
    let certified = retries(&mut local, h, retry)?;
    let direct = evidence::direct_retry(&mut local, h)?;
    let restored = queries::restored(local.service(), h)?;
    if restored != expected {
        return Err("restored queries differ".into());
    }
    let secondary = evidence::rebuild(&dir.join("regenerated"), local.service(), h)?;
    Ok(
        json!({"restore_ns":restore_ns,"restore_check_ns":ns(clock),"certified":certified,
        "direct":direct,"regenerated":secondary,"exams":restored.len(),"voters":local.voters()?}),
    )
}

fn arm(root: &Path, name: &str, seed: &Seal) -> Result<Value> {
    let started = Instant::now();
    let process = Resource::sample()?;
    let dir = root.join(name);
    mkdir(&dir)?;
    let db = dir.join("authority");
    backup::restore(&root.join("seed"), seed, &db)?;
    let initial = Instant::now();
    let mut local = Local::open(&db, seed.config, 2)?;
    let open_ns = ns(initial);
    if local.head() != &seed.head {
        return Err("not the signed genesis".into());
    }
    let mut h = History::new(seed.config.domain);
    let mut samples = vec![];
    before_loss(&mut local, &mut h, &mut samples)?;
    let pending = Pinned::start(&dir, local.service())?;
    let artifact = root.join("model.json");
    let policy = Arc::new(Policy::new(
        (name == "Learned").then_some(artifact.as_path()),
    )?);
    let projection = dir.join("projections");
    let mut routes = Routes::start(
        &projection,
        local.service(),
        policy.clone(),
        name != "Native",
    )?;
    compare_all(&local, &h, &mut routes)?;
    let (mut local, losses) = fault::interrupt(&dir, local, &mut h)?;
    compare_all(&local, &h, &mut routes)?;
    let certified = interactive(&mut local, &mut h, &mut samples)?;
    compare_all(&local, &h, &mut routes)?;
    let tear = Footprint::at(&db)?;
    let begin = Resource::sample()?;
    let (mut local, load) = mixed::execute(local, &db, &mut h, |db, h, g| {
        routes.mixed(db.service(), h, g)
    })?;
    let end = Resource::sample()?;
    local.isolate(2)?;
    h.direct(local.service_mut(), 73)?;
    let resume = Pinned::resume(&dir, local.service(), &h, &pending)?;
    let replayed = retries(&mut local, &h, &certified)?;
    for b in 0..3 {
        samples.push(queries::audit(local.service(), &h, b, 73)?);
    }
    compare_all(&local, &h, &mut routes)?;
    local.isolate(0)?;
    let mut stale = local.renew(2)?;
    let next = script::command(local.service(), 74)?;
    if stale.commit(&next).is_ok() || stale.read(0, Read::View(0, None)).is_ok() {
        return Err("old owner survived new term".into());
    }
    drop(stale);
    policy.rollback();
    policy_changes(&mut local, &mut h, &mut routes, &mut samples)?;
    let active = routes.verify(local.service())?;
    routes.reopen(local.service())?;
    for b in 0..3 {
        for slot in [8, 19, 24, 72, 80] {
            let v = view(local.service(), actor(b), b, Some(slot))?;
            routes.compare(local.service(), &h, &v, 0)?;
        }
    }
    let after_open = routes.verify(local.service())?;
    let results = queries::restored(local.service(), &h)?;
    let network = local.traffic()?;
    let voters = local.voters()?;
    let head = local.head().clone();
    let config = local.config();
    drop(local);
    if !matches!(
        Replica::open(&db.join("learner"), seed.config, 0),
        Err(qoredb::quorum::Failure::Stale)
    ) {
        return Err("retired membership was accepted".into());
    }
    let footprint = Footprint::at(&db)?;
    let duplicate = if name == "Native" {
        Footprint::default()
    } else {
        Footprint::at(&projection)?
    };
    let archive = dir.join("backup");
    let start = Instant::now();
    let seal = backup::capture(&db, config, &head, &archive)?;
    let backup_ns = ns(start);
    if backup::verify(&root.join("seed"), &seal).is_ok() {
        return Err("old backup passed current fence".into());
    }
    write(&dir.join("seal.json"), &seal)?;
    let restored = reopen(&dir, &seal, &h, &certified, &results)?;
    write(&dir.join("history.json"), &h.log)?;
    write(&dir.join("mixed.json"), &load)?;
    write(&dir.join("exams.json"), &results)?;
    let facts = resources::inventory(&h);
    let measurements = json!({"start":process,"before_mixed":begin,"after_mixed":end,
        "done":Resource::sample()?,"open_ns":open_ns,"total_ns":ns(started),"backup_ns":backup_ns,
        "initial_authority":tear,"authority":footprint,"projection":duplicate,"energy_joules":null});
    let report = json!({"arm":name,"config":config,"head":head,"inventory":facts,
        "outcomes":sha(&encode(&h.log)?),"results":sha(&encode(&results)?),"seal":seal.sha256,
        "backed_up":seal.bytes,"voters":voters,"network":network,"projection":active,
        "reopened_projection":after_open,"transitions":routes.generations,"published_reads":routes.visits,
        "checks":routes.controls,"policy":policy.snapshot()?,"observations":samples,"losses":losses,
        "subscriber":resume,"promoted_retries":replayed,"restored":restored,"resources":measurements,
        "refused":["wrong_actor","old_term_write","old_term_read","stale_membership","old_package",
            "withdrawn_branch","old_policy","erase_rewrite","missing_majority","changed_retry"]});
    write(&dir.join("arm.json"), &report)?;
    Ok(report)
}

pub fn all(root: &Path) -> Result<Value> {
    let expected: Value = serde_json::from_slice(PLAN).map_err(|e| e.to_string())?;
    if expected["arms"] != json!(ARMS)
        || expected["groups"] != script::GROUPS
        || expected["mixed_start"] != script::FIRST
        || expected["deadline_us"] != mixed::DEADLINE / 1000
        || expected["interval_us"] != mixed::PERIOD / 1000
        || expected["payload_floor"] != qoredb_goals::FLOOR_LOGICAL_RETAINED_BYTES
    {
        return Err("reference grid changed".into());
    }
    mkdir(root)?;
    let seed = genesis(root)?;
    let training = policy::calibrate(root)?;
    write(&root.join("calibration.json"), &training)?;
    let mut reports = vec![];
    for name in ARMS {
        let report = arm(root, name, &seed).map_err(|e| format!("{name}: {e}"))?;
        reports.push(report);
    }
    evidence::publish(root, &seed, &reports, sha(PLAN), sha(PROTOCOL))
}
