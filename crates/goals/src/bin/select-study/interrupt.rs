//! Reconstruct a derived index only from authenticated log and record bytes.
use super::*;
use qoredb_goals::{
    edge::canopy::WIDTH,
    temporal::{
        Choice, PAGE,
        index::Hash,
        reader::{Query, State},
    },
};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Write},
    os::unix::process::ExitStatusExt,
    process::{Command, Stdio},
};

const SHAPE: &str = "Corrections";
const LAYOUT: &str = "Log";

fn derive(root: &Path, authority: &[u8]) -> Result<(index::Index, Vec<Fact>)> {
    if authority.len() < 128 {
        return Err("short trusted anchor".into());
    }
    let raw = fs::read(root.join("feed.bin"))?;
    let facts = index::decode(&raw)?;
    let table = index::make(SHAPE, LAYOUT, &facts)?;
    let identity = index::identity(&facts, SHAPE, LAYOUT, 4);
    let hash: Hash = authority[32..64].try_into()?;
    if index::anchor(&table, &raw, hash, identity, 4) != authority {
        return Err("feed cannot reconstruct the committed temporal index".into());
    }
    let stored = fs::read(root.join("records.bin"))?;
    if stored.len() != temporal::STARS * edge::PAGES * WIDTH {
        return Err("short prior records".into());
    }
    for (i, bytes) in stored.as_chunks::<WIDTH>().0.iter().enumerate() {
        let ord = i / edge::PAGES;
        let page = i % edge::PAGES;
        let opened = edge::temporal::open(bytes, &hash, &identity, ord, page)?;
        for v in opened.facts {
            let k = ord % KEYS;
            if temporal::ordinal(SHAPE, LAYOUT, k, v.band as usize) != ord
                || v != facts[(ord / KEYS * 9 + v.slot()) * KEYS + k]
            {
                return Err("selection differs from replay".into());
            }
        }
    }
    Ok((table, facts))
}

fn witness(dir: &Path, pin: &str) -> Result<Vec<u8>> {
    let bytes = fs::read(dir.join("source/anchor.bin"))?;
    if sha256_hex(&bytes) != pin {
        return Err("wrong installation generation".into());
    }
    Ok(bytes)
}

fn pause(stage: &str) -> Result<()> {
    println!("{stage}");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Err("installer unexpectedly continued".into())
}

pub(super) fn child(dir: &Path, pin: &str, stage: &str) -> Result<()> {
    let authority = witness(dir, pin)?;
    let (table, _) = derive(&dir.join("source"), &authority)?;
    let work = dir.join("generation");
    let pending = work.join("pending");
    if stage == "partial" {
        fs::create_dir(&work)?;
        disk::put(&pending, &table.bytes[..PAGE])?;
        File::open(&work)?.sync_all()?;
        return pause(stage);
    }
    if stage != "sealed" || fs::read(&pending)? != table.bytes[..PAGE] {
        return Err("wrong partial table".into());
    }
    disk::put(&work.join("index.bin"), &table.bytes)?;
    for file in ["feed.bin", "records.bin", "anchor.bin"] {
        disk::put(&work.join(file), &fs::read(dir.join("source").join(file))?)?;
    }
    fs::remove_file(pending)?;
    if fs::read(work.join("anchor.bin"))? != authority
        || fs::read(work.join("index.bin"))? != table.bytes
    {
        return Err("installer changed the table".into());
    }
    derive(&work, &authority)?;
    disk::put(&work.join("seal"), pin.as_bytes())?;
    File::open(work)?.sync_all()?;
    pause(stage)
}

fn kill(dir: &Path, pin: &str, stage: &str) -> Result<()> {
    let mut child = Command::new(env::current_exe()?)
        .arg("install")
        .arg(dir)
        .arg(pin)
        .arg(stage)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().ok_or("no installer output")?).read_line(&mut line)?;
    if line.trim() != stage {
        let _ = child.kill();
        let output = child.wait_with_output()?;
        return Err(format!(
            "installer failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let result = if stage == "sealed" {
        withdraw(dir, pin)
    } else {
        Ok(())
    };
    child.kill()?;
    if child.wait()?.signal() != Some(9) {
        return Err("expected SIGKILL".into());
    }
    result
}

fn refuse(dir: &Path, pin: &str, expected: &str) -> Result<()> {
    let out = Command::new(env::current_exe()?)
        .arg("install")
        .arg(dir)
        .arg(pin)
        .arg("sealed")
        .output()?;
    if out.status.code() != Some(1)
        || !out.stdout.is_empty()
        || !String::from_utf8_lossy(&out.stderr).contains(expected)
    {
        return Err("damaged install was not rejected correctly".into());
    }
    Ok(())
}

fn gate(dir: &Path, pin: &str, minimum: u64, snapshot: bool) -> Result<&'static str> {
    let path = if snapshot { "snapshot" } else { "current" };
    let state: Value = serde_json::from_slice(&fs::read(dir.join(path))?)?;
    if state["pin"] != pin || state["epoch"].as_u64().is_none_or(|e| e < minimum) {
        return Ok("Expired");
    }
    if state["granted"] != true {
        return Ok("Withdrawn");
    }
    if !dir.join("generation/seal").exists() {
        return Ok("Partial");
    }
    if !dir.join("selected").exists() {
        return Ok("Unselected");
    }
    if fs::read(dir.join("generation/seal"))? != pin.as_bytes()
        || fs::read(dir.join("selected"))? != pin.as_bytes()
    {
        return Err("generation selection mismatch".into());
    }
    Ok("Ready")
}

fn failure_trial(dir: &Path, src: &Path, pin: &str) -> Result<()> {
    fs::create_dir(dir)?;
    let source = dir.join("source");
    fs::create_dir(&source)?;
    for path in ["feed.bin", "records.bin", "anchor.bin"] {
        disk::put(&source.join(path), &fs::read(src.join(path))?)?;
    }
    let state = serde_json::to_vec(&json!({"epoch":4,"pin":pin,"granted":true}))?;
    disk::put(&dir.join("current"), &state)?;
    disk::put(&dir.join("snapshot"), &state)?;
    File::open(&source)?.sync_all()?;
    File::open(dir)?.sync_all()?;
    kill(dir, pin, "partial")?;
    if gate(dir, pin, 4, false)? != "Partial" {
        return Err("incomplete install exposed".into());
    }
    let pending = dir.join("generation/pending");
    let raw = fs::read(&pending)?;
    refuse(dir, &"0".repeat(64), "wrong installation generation")?;
    let mut wrong = raw.clone();
    wrong[4] ^= 1;
    fs::write(&pending, wrong)?;
    refuse(dir, pin, "wrong partial table")?;
    fs::write(&pending, raw)?;
    kill(dir, pin, "sealed")?;
    if gate(dir, pin, 5, false)? != "Withdrawn" {
        return Err("stale activation allowed".into());
    }
    Ok(())
}

fn withdraw(dir: &Path, pin: &str) -> Result<()> {
    if gate(dir, pin, 4, false)? != "Unselected" {
        return Err("sealed staging was selected".into());
    }
    let deny = serde_json::to_vec(&json!({"epoch":5,"pin":pin,"granted":false}))?;
    disk::put(&dir.join("updated"), &deny)?;
    fs::rename(dir.join("updated"), dir.join("current"))?;
    File::open(dir)?.sync_all()?;
    Ok(())
}

pub(super) fn exercise(data: &Path, dir: &Path, create: bool) -> Result<Value> {
    let src = data.join("history/Corrections-Log");
    let pin = sha256_hex(&fs::read(src.join("anchor.bin"))?);
    if create {
        failure_trial(dir, &src, &pin)?;
    }
    let authority = witness(dir, &pin)?;
    if fs::read(dir.join("snapshot"))?
        != serde_json::to_vec(&json!({"epoch":4,"pin":pin,"granted":true}))?
        || fs::read(dir.join("current"))?
            != serde_json::to_vec(&json!({"epoch":5,"pin":pin,"granted":false}))?
        || fs::read_dir(dir)?.count() != 4
        || fs::read_dir(dir.join("source"))?.count() != 3
        || gate(dir, &pin, 5, false)? != "Withdrawn"
        || gate(dir, &pin, 5, true)? != "Expired"
        || dir.join("selected").exists()
    {
        return Err("current fence did not survive".into());
    }
    let target = dir.join("generation");
    let (table, facts) = derive(&target, &authority)?;
    if fs::read(target.join("index.bin"))? != table.bytes
        || fs::read(target.join("seal"))? != pin.as_bytes()
        || table.bytes != fs::read(src.join("index.bin"))?
        || fs::read(target.join("anchor.bin"))? != authority
    {
        return Err("reconstructed map mismatch".into());
    }
    for path in ["anchor.bin", "feed.bin", "records.bin"] {
        if fs::read(dir.join("source").join(path))? != fs::read(target.join(path))? {
            return Err("changed source evidence".into());
        }
    }
    if fs::read_dir(&target)?.count() != 5 || dir.join("source/index.bin").exists() {
        return Err("unexpected installed files".into());
    }
    let good = Fence::allowed(edge::digest(b"pinned", &[&authority]));
    let mut reader = Reader::new(&target, LAYOUT, good.anchor, false)?;
    let mut blocked = 0usize;
    for key in &facts[..KEYS] {
        for branch in 0..3 {
            let q = Query {
                key: key.key,
                branch,
                cut: 10,
                choice: Choice::Effective(4),
                page: 1,
            };
            let withdrawn = Fence {
                branches: 0,
                epoch: 5,
                ..good
            };
            if reader.point(q, good, withdrawn)?.state != State::Unauthorized {
                return Err("response escaped withdrawal".into());
            }
            blocked += 1;
        }
    }
    let map = table.bytes.len();
    let data_bytes = fs::metadata(target.join("records.bin"))?.len();
    Ok(
        json!({"schema":"qoredb-select/install/v1","qualification_evidence":false,
        "plan_sha256":sha256_hex(PLAN),"signals":[9,9],"anchor":pin,"feed_positions":36,
        "pinned_controls":blocked,"pending_bytes":PAGE,"map_bytes":map,"map_sha256":sha256_hex(&table.bytes),
        "record_bytes":data_bytes,"feed_bytes":facts.len()*32,"source_index_bytes":0,
        "rebuild_check":"from-protected-feed","blocked":["partial","wrong_generation","corrupt_pending","unselected","withdrawn","snapshot"],
        "current":"Withdrawn","backup":"Expired","exposures":0}),
    )
}
