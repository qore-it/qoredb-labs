use super::{Bill, Case, bill, meter, probes};
use crate::{
    Result, encode, fault, mkdir, ns,
    queries::{self, Exam, Pinned},
    resources::{self, Footprint, Resource},
    run,
    script::{self, History, Outcome},
    sha, write,
};
use qoredb::{
    handoff::branches::Edit,
    quorum::{Head, Mode, Read},
};
use qoredb_reference::{
    backup::{self, Seal},
    checked,
    local::Local,
    view,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Instant};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Seeds {
    pub shallow: Seal,
    deep: Option<Seal>,
    log: Vec<Outcome>,
    held: String,
    losses: Vec<Value>,
    exams: Vec<Exam>,
}

impl Seeds {
    fn get(&self, warm: u64) -> Result<&Seal> {
        if warm == 0 {
            return Ok(&self.shallow);
        }
        self.deep
            .as_ref()
            .filter(|s| s.head.slot == 24 + 4 * warm)
            .ok_or("missing starting depth".into())
    }
    pub fn verify(&self, root: &Path) -> Result<()> {
        if self.shallow.head.slot != 24
            || self.shallow.config.placement != [10, 20, 30]
            || self.shallow.config.generation != 1
            || self.log.len() as u64 != self.deep.as_ref().map_or(24, |s| s.head.slot)
            || !(24..=504).contains(&self.log.len())
            || !self.log.len().is_multiple_of(4)
            || self.losses.len() != 2
            || self.losses[0]["phase"] != "Accepted"
            || self.losses[1]["phase"] != "Applied"
            || self.losses.iter().enumerate().any(|(i, x)| {
                x["recovered"]["slot"] != i + 9 || x["receipt"] != json!(self.log[i + 8].receipt)
            })
            || self
                .losses
                .iter()
                .any(|x| x["signal"] != 9 || x["changed_rejected"] != true)
            || self.exams.len() != 20
            || sha(&fs::read(root.join("subscriber.json")).map_err(|e| e.to_string())?) != self.held
        {
            return Err("incomplete fault and pin evidence".into());
        }
        History::prefix(self.shallow.config.domain, &self.log, 120)?;
        backup::verify(&root.join("start-0"), &self.shallow)?;
        if let Some(deep) = &self.deep {
            if deep.config != self.shallow.config
                || deep.head.slot != self.log.len() as u64
                || deep.head.slot <= 24
            {
                return Err("different prefix histories".into());
            }
            backup::verify(
                &root.join(format!("start-{}", (deep.head.slot - 24) / 4)),
                deep,
            )?;
        }
        Ok(())
    }
}

pub(super) fn establish(root: &Path, warm: u64) -> Result<Seeds> {
    let db = root.join("authority");
    let mut service = Local::create(&db, [10, 20, 30])?;
    let mut h = History::new(service.config().domain);
    let mut exams = vec![];
    run::before_loss(&mut service, &mut h, &mut exams)?;
    let held = Pinned::start(root, service.service())?;
    let (mut service, losses) = fault::interrupt(root, service, &mut h)?;
    run::interactive(&mut service, &mut h, &mut exams)?;
    let head = service.head().clone();
    let config = service.config();
    drop(service);
    let shallow = backup::capture(&db, config, &head, &root.join("start-0"))?;
    let deep = if warm > 0 {
        let mut db_handle = Local::open(&db, config, 7)?;
        h = History::prefix(config.domain, &h.log, warm)?;
        for _ in 0..warm {
            let (tx, group) =
                script::prepare(db_handle.service(), &h.oracle, db_handle.head().slot + 1)?;
            let outcome = checked(db_handle.service_mut().certify(Mode::Ordered, &tx))?;
            h.accept_group(group, &outcome)?;
        }
        let through = db_handle.head().clone();
        drop(db_handle);
        Some(backup::capture(
            &db,
            config,
            &through,
            &root.join(format!("start-{warm}")),
        )?)
    } else {
        None
    };
    let seeds = Seeds {
        shallow,
        deep,
        log: h.log,
        held,
        losses,
        exams,
    };
    seeds.verify(root)?;
    Ok(seeds)
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Record {
    pub case: Case,
    pub bill: Bill,
    pub head: Head,
    pub history: String,
    pub answers: String,
    pub validation: String,
    raw: String,
    seal: String,
    detail: String,
    retained: u64,
    frames: u64,
    package: u64,
}

fn retire(l: &mut Local, h: &mut History, root: &Path, seed: &Seeds) -> Result<Value> {
    let end = l.head().slot;
    l.isolate(2)?;
    h.direct(l.service_mut(), end + 1)?;
    let resume = Pinned::resume(root, l.service(), h, &seed.held)?;
    l.isolate(0)?;
    let mut old = l.renew(2)?;
    let action = script::command_at(l.service(), end + 2, end)?;
    if old.read(0, Read::View(0, None)).is_ok() || old.commit(&action).is_ok() {
        return Err("old session served".into());
    }
    drop(old);
    let current = view(l.service(), 0, 0, None)?;
    h.direct(l.service_mut(), end + 2)?;
    queries::refused(l.service(), &current)?;
    queries::check_exclusion(l.service(), 9, Edit::Denied)?;
    h.direct(l.service_mut(), end + 3)?;
    if view(l.service(), 7, 1, None).is_ok() {
        return Err("revoked reader served".into());
    }
    h.direct(l.service_mut(), end + 4)?;
    view(l.service(), 7, 1, None)?;
    h.direct(l.service_mut(), end + 5)?;
    h.direct(l.service_mut(), end + 6)?;
    queries::check_exclusion(l.service(), 31, Edit::Erased)?;
    for n in [7, 8] {
        h.direct(l.service_mut(), end + n)?;
    }
    Ok(
        json!({"resume":resume,"old_term_refused":true,"old_grant_refused":true,"erase_checked":true}),
    )
}

fn validate(l: &mut Local, h: &History, end: u64) -> Result<String> {
    let head = l.head().clone();
    for i in [6, 7, 9, 10, 19, 20, end + 1, end + 7, end + 8] {
        let row = &h.log[i as usize - 1];
        if checked(l.service_mut().commit(&row.intent))? != row.receipt || l.head() != &head {
            return Err("retry changed domain".into());
        }
    }
    let mut results = vec![];
    for b in 0..3 {
        for cut in [8, 10, 24, end, end + 8] {
            results.push(queries::audit(l.service(), h, b, cut)?);
        }
    }
    Ok(sha(&encode(&results)?))
}

fn answers(rows: &meter::Run) -> Result<String> {
    Ok(sha(&encode(
        &rows
            .offers
            .iter()
            .flat_map(|r| r.pair.iter().map(|p| &p.intermediate).chain([&r.trace]))
            .collect::<Vec<_>>(),
    )?))
}

fn frames(seal: &Seal) -> u64 {
    seal.members
        .iter()
        .flat_map(|m| &m.stores)
        .map(|s| s.frames)
        .sum()
}

pub(super) fn measure(root: &Path, seeds: &Seeds, case: Case) -> Result<Record> {
    let dir = root.join(case.name());
    mkdir(&dir)?;
    let db = dir.join("db");
    let seed = seeds.get(case.warm)?;
    let started = Instant::now();
    backup::restore(&root.join(format!("start-{}", case.warm)), seed, &db)?;
    let opened = Instant::now();
    let local = Local::open(&db, seed.config, 8)?;
    if local.head() != &seed.head {
        return Err("wrong starting authority".into());
    }
    let mut h = History::scheduled(
        seed.config.domain,
        &seeds.log[..case.start() as usize],
        case.warm + case.groups,
        case.width(),
    )?;
    let opening = ns(opened);
    let start = Resource::sample()?;
    let before_meter = ns(started);
    let (mut local, measured) = meter::execute(local, &db, &mut h, case)?;
    let timed_and_setup = ns(started);
    let resources = Resource::sample()?;
    let bill = bill::bill(&measured)?;
    let tail = retire(&mut local, &mut h, root, seeds)?;
    let head = local.head().clone();
    let config = local.config();
    let validation = validate(&mut local, &h, case.end())?;
    let voters = local.voters()?;
    drop(local);
    let footprint = Footprint::at(&db)?;
    let start_backup = Instant::now();
    let archive = dir.join("backup");
    let seal = backup::capture(&db, config, &head, &archive)?;
    let backup_ns = ns(start_backup);
    let inventory = resources::inventory(&h);
    let raw = encode(&measured)?;
    let log = encode(&h.log)?;
    let detail = json!({"voters":voters,"controls":tail,"inventory":inventory,"footprint":footprint,
        "resources_before":start,"resources_after":resources,"open_ns":opening,"backup_ns":backup_ns,
        "until_capture_ns":ns(started),"before_meter_ns":before_meter,
        "meter_setup_ns":timed_and_setup-before_meter-measured.drain-measured.promote_ns});
    write(&dir.join("seal.json"), &seal)?;
    write(&dir.join("detail.json"), &detail)?;
    crate::save(&dir.join("trace.json"), &raw)?;
    crate::save(&dir.join("history.json"), &log)?;
    let row = Record {
        case,
        bill,
        head,
        history: sha(&log),
        answers: answers(&measured)?,
        validation,
        raw: sha(&raw),
        seal: sha(&encode(&seal)?),
        detail: sha(&encode(&detail)?),
        retained: inventory["retained_bytes"]
            .as_u64()
            .ok_or("missing retention")?,
        frames: frames(&seal),
        package: seal.bytes,
    };
    // Drop only the disposable writer after a verified, fully audited package exists.
    fs::remove_dir_all(&db).map_err(|e| e.to_string())?;
    write(&dir.join("receipt.json"), &row)?;
    eprintln!(
        "{} timely {}/{} served {} B/s reserve {}",
        case.name(),
        row.bill.timely,
        case.groups,
        row.bill.served_bps,
        row.bill.reserved
    );
    Ok(row)
}

pub(super) fn audit(
    root: &Path,
    seeds: &Seeds,
    row: &Record,
    scratch: &Path,
    retries: &mut super::retry::Replay,
) -> Result<Value> {
    let dir = root.join(row.case.name());
    let case = row.case;
    let log: Vec<Outcome> =
        super::pinned(&dir.join("history.json"), &row.history, "changed history")?;
    let run: meter::Run = super::pinned(&dir.join("trace.json"), &row.raw, "changed trace")?;
    let seal: Seal = super::pinned(&dir.join("seal.json"), &row.seal, "changed seal")?;
    let detail: Value = super::pinned(&dir.join("detail.json"), &row.detail, "changed detail")?;
    if fs::read(dir.join("receipt.json")).map_err(|e| e.to_string())? != encode(row)? {
        return Err("different measurement receipt".into());
    }
    if run.case != case || bill::bill(&run)? != row.bill || answers(&run)? != row.answers {
        return Err("different clocks or bill".into());
    }
    let seed = seeds.get(case.warm)?;
    if log.len() != case.end() as usize + 8
        || !log.starts_with(
            seeds
                .log
                .get(..case.start() as usize)
                .ok_or("prefix missing")?,
        )
    {
        return Err("wrong chronology".into());
    }
    let controls = &detail["controls"];
    let voters = detail["voters"].as_array().ok_or("no promoted voters")?;
    if voters.len() != 3
        || voters.iter().any(|v| {
            v["publication"]["debt"] != 0
                || v["publication"]["durable"] != case.end() + 8
                || v["snapshot"]["head"] != json!(row.head)
                || !v["snapshot"]["pending"].is_null()
        })
        || controls["old_term_refused"] != true
        || controls["old_grant_refused"] != true
        || controls["erase_checked"] != true
        || controls["resume"]["saved_sha256"] != seeds.held
    {
        return Err("missing membership or policy controls".into());
    }
    if seal.head != row.head
        || seal.config.generation != 2
        || seed.config.domain != seal.config.domain
        || seal.head.slot != case.end() + 8
        || seal.head.policy != case.end() + 6
        || frames(&seal) != row.frames
        || seal.bytes != row.package
    {
        return Err("wrong final seal".into());
    }
    let mut h = History::scheduled(
        seed.config.domain,
        &log[..case.end() as usize],
        case.groups + case.warm,
        case.width(),
    )?;
    retries.prepare(root, seeds, scratch, &run, &h)?;
    let copy = scratch.join(case.name());
    let start = Instant::now();
    backup::restore(&dir.join("backup"), &seal, &copy)?;
    let restore_ns = ns(start);
    let mut local = Local::open(&copy, seal.config, 3)?;
    let open_ns = ns(start) - restore_ns;
    for offer in &run.offers {
        let index = if let Some(p) = &offer.pair {
            probes::verify(local.service(), &h.oracle, offer.id * 2, &p.intermediate)?;
            offer.id * 2 + 1
        } else {
            offer.id
        };
        probes::verify(local.service(), &h.oracle, index, &offer.trace)?;
    }
    for x in &log[case.end() as usize..] {
        h.add(x.clone())?;
    }
    let inventory = resources::inventory(&h);
    if inventory["retained_bytes"] != row.retained
        || inventory != detail["inventory"]
        || local.head() != &row.head
        || validate(&mut local, &h, case.end())? != row.validation
    {
        return Err("different history after restore".into());
    }
    let checked_ns = ns(start) - restore_ns - open_ns;
    let certified = retries.check(&mut local, &h, &run)?;
    let retry_ns = ns(start) - restore_ns - open_ns - checked_ns;
    drop(local);
    fs::remove_dir_all(copy).map_err(|e| e.to_string())?;
    Ok(
        json!({"case":case,"restore_ns":restore_ns,"open_ns":open_ns,"checked_ns":checked_ns,
        "certified":certified,"retry_ns":retry_ns}),
    )
}
