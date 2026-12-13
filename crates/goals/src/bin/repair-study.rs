//! Destructive loss of generated cold files, with a real repair worker restart.
#[path = "repair-study/codec/mod.rs"]
mod codec;
#[path = "repair-study/frontier.rs"]
mod frontier;
#[path = "repair-study/history.rs"]
mod history;
#[path = "repair-study/review.rs"]
mod review;
#[path = "repair-study/storage.rs"]
mod storage;

use codec::{ALL, Layout};
use qoredb_goals::canonical::sha256_hex as hex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    env,
    error::Error,
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::process::ExitStatusExt,
    path::Path,
    process::{Command, Stdio},
};
use storage::{Manifest, Work, put, sync};

const SPEC: &[u8] = include_bytes!("../../../../docs/research/repair-plan.json");
const COUNT: usize = 12;
const EXTENT: usize = 163_840;
const STOP: usize = 5;
type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cell {
    layout: Layout,
    lost: usize,
    slow: usize,
    absent: bool,
    reuse: bool,
}

impl Cell {
    fn omit(self) -> Option<usize> {
        self.absent.then_some(self.slow)
    }
    fn fast(self) -> [usize; 2] {
        let mut others = (0..4).filter(|&z| z != self.lost && z != self.slow);
        [others.next().unwrap(), others.next().unwrap()]
    }
}

fn paused() -> Result<()> {
    println!("prepared");
    io::stdout().flush()?;
    io::stdin().read_line(&mut String::new())?;
    Err("worker should have been killed".into())
}

fn resume_check(dir: &Path, m: &Manifest) -> Result<()> {
    for i in 0..COUNT {
        let file = dir.join(format!("extent-{i}"));
        let record = dir.join(format!("service-{i}"));
        if file.try_exists()? != (i < STOP) || record.try_exists()? != (i < STOP) {
            return Err("noncontiguous installation".into());
        }
        if i < STOP {
            m.check(i, &fs::read(file)?)?;
        }
    }
    m.check(STOP, &fs::read(dir.join("pending"))?)
}

fn worker(dir: &Path, digest: &str, resume: bool) -> Result<()> {
    let m = Manifest::open(dir, digest)?;
    let c = m.cell;
    if resume {
        resume_check(dir, &m)?;
    }
    let cold = m.full(dir, c.fast())?;
    let service = dir.join("live");
    if !resume {
        fs::create_dir(&service)?;
        history::create(&service, &cold)?;
    }
    let pending = dir.join("pending");
    for i in (if resume { STOP } else { 0 })..COUNT {
        if !resume || i != STOP {
            let (w, data) = m.build(dir, i)?;
            put(&pending, &data)?;
            put(&dir.join(format!("work-{i}")), &serde_json::to_vec(&w)?)?;
            sync(dir)?;
            if !resume && i == STOP {
                return paused();
            }
        }
        fs::rename(&pending, dir.join(format!("extent-{i}")))?;
        sync(dir)?;
        let result = history::step(&service, &cold, i)?;
        put(
            &dir.join(format!("service-{i}")),
            &serde_json::to_vec(&result)?,
        )?;
        sync(dir)?;
    }
    let restored = m.full(dir, [c.lost, c.fast()[0]])?;
    let final_state = history::finish(&service, &restored)?;
    put(&dir.join("finished"), &serde_json::to_vec(&final_state)?)?;
    sync(dir)
}

fn fault_controls(dir: &Path, m: &Manifest, digest: &str) -> Result<()> {
    if Manifest::open(dir, &hex(b"different physical generation")).is_ok() {
        return Err("accepted wrong generation".into());
    }
    let replace = |path: &Path| -> Result<()> {
        let mut raw = fs::read(path)?;
        raw[0] ^= 1;
        fs::write(path, &raw)?;
        Ok(())
    };
    let pending = dir.join("pending");
    replace(&pending)?;
    if resume_check(dir, m).is_ok() {
        return Err("accepted corrupt pending".into());
    }
    replace(&pending)?;
    let done = dir.join("extent-2");
    let hole = dir.join("hole");
    fs::rename(&done, &hole)?;
    if resume_check(dir, m).is_ok() {
        return Err("accepted hole".into());
    }
    fs::rename(hole, done)?;
    let spare = dir.join("spare");
    replace(&spare)?;
    if m.build(dir, 0).is_ok() {
        return Err("accepted corrupt spare".into());
    }
    replace(&spare)?;
    let c = m.cell;
    let z = c.layout.recipe(c.lost, c.omit(), 0)?[0].0;
    let zone = dir.join(format!("zone-{z}"));
    let away = dir.join("away");
    fs::rename(&zone, &away)?;
    if m.build(dir, 1).is_ok() {
        return Err("ignored missing required source".into());
    }
    fs::rename(away, zone)?;
    sync(dir)?;
    resume_check(dir, &Manifest::open(dir, digest)?)
}

fn run_cell(dir: &Path, c: Cell, cold: &[Vec<u8>]) -> Result<Value> {
    let m = storage::seed(dir, c, cold)?;
    let manifest = serde_json::to_vec(&m)?;
    let digest = hex(&manifest);
    let mut cmd = Command::new(env::current_exe()?);
    cmd.arg("start").arg(dir).arg(&digest);
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut line = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut line)?;
    if line != "prepared\n" {
        let _ = child.kill();
        return Err(format!("worker did not prepare: {}", child.wait()?).into());
    }
    child.kill()?;
    let signal = child.wait()?.signal();
    if signal != Some(9) {
        return Err("no SIGKILL".into());
    }
    let controls = c.reuse && c.lost == 0 && c.slow == 1 && c.absent;
    if controls {
        fault_controls(dir, &m, &digest)?;
    }
    let status = Command::new(env::current_exe()?)
        .arg("resume")
        .arg(dir)
        .arg(&digest)
        .status()?;
    if !status.success() {
        return Err(format!("resume failed {c:?}: {status}").into());
    }
    let mut work = vec![];
    let mut service = vec![];
    for i in 0..COUNT {
        let raw = fs::read(dir.join(format!("work-{i}")))?;
        let w: Work = serde_json::from_slice(&raw)?;
        let target = fs::read(dir.join(format!("extent-{i}")))?;
        m.check(i, &target)?;
        if hex(&target) != w.digest || w.written != target.len() {
            return Err("bad installed bytes".into());
        }
        work.push(w);
        service.push(serde_json::from_slice::<Value>(&fs::read(
            dir.join(format!("service-{i}")),
        )?)?);
    }
    let finished: Value = serde_json::from_slice(&fs::read(dir.join("finished"))?)?;
    let n = m.width * m.size;
    let counts = json!({"manifest_bytes":manifest.len(),"repair_syncs":COUNT*4,
        "resume_read":(STOP+1)*n,"service_source_read":4*COUNT*n,
        "final_pair_read":2*COUNT*n,"oracle_read":COUNT*n,
        "service_receipt_syncs":2*(COUNT+1)});
    Ok(
        json!({"cell":c,"manifest_sha256":digest,"counts":counts,"fault_controls":controls,
        "signal":signal,"work":work,"service":service,"finished":finished}),
    )
}

fn study(out: &Path) -> Result<()> {
    let spec: Value = serde_json::from_slice(SPEC)?;
    if spec["extents"] != COUNT
        || spec["extent_bytes"] != EXTENT
        || spec["restart_after"] != STOP
        || spec["layouts"] != json!(ALL)
    {
        return Err("case plan mismatch".into());
    }
    fs::create_dir(out)?;
    let cold: Vec<_> = (0..COUNT).map(history::extent).collect();
    let checks = history::controls(&cold)?;
    let mut codes = vec![];
    let mut results = vec![];
    let dir = out.join("cell");
    for layout in ALL {
        codes.push(frontier::check(layout, &cold[0])?);
        for lost in 0..4 {
            for slow in (0..4).filter(|&s| s != lost) {
                for absent in [false, true] {
                    for reuse in [false, true] {
                        let c = Cell {
                            layout,
                            lost,
                            slow,
                            absent,
                            reuse,
                        };
                        let row = run_cell(&dir, c, &cold)?;
                        results.push(row);
                        fs::remove_dir_all(&dir)?;
                    }
                }
            }
        }
    }
    let report = json!({"schema":"qoredb-repair/files/v1","plan_sha256":hex(SPEC),
        "qualification_evidence":false,"canonical":cold.iter().map(|x|hex(x)).collect::<Vec<_>>(),
        "checks":checks,"codes":codes,"cases":results});
    let bytes = serde_json::to_vec(&report)?;
    put(&out.join("files.json"), &bytes)?;
    sync(out)?;
    println!(
        "{}",
        json!({"cases":results.len(),"files_sha256":hex(&bytes)})
    );
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [out] => study(Path::new(out)),
        [mode, path, scratch] if mode == "review" => {
            review::verify(Path::new(path), Path::new(scratch))
        }
        [mode, dir, digest] if mode == "start" || mode == "resume" => {
            worker(Path::new(dir), digest, mode == "resume")
        }
        _ => Err("usage: repair-study FRESH_DIRECTORY | review FILES_JSON FRESH_DIRECTORY".into()),
    }
}
