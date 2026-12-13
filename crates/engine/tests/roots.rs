//! One durable-wave exercise per cell, in a disposable enrolled domain.
#[path = "roots/history.rs"]
mod history;
#[path = "roots/interrupted.rs"]
mod interrupted;

use qoredb::roots::*;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{self, Command};
use std::time::Instant;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Cell {
    mode: Authority,
    layout: Layout,
    width: u8,
    useful: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
enum Job {
    Publish(Cell),
    Prepare(Cell),
    Vote(Cell, u8, u16),
    Seal(u16),
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Io {
    rchar: u64,
    wchar: u64,
    reads: u64,
    writes: u64,
    read_bytes: u64,
    write_bytes: u64,
}

impl Io {
    fn sample() -> Self {
        let data = fs::read_to_string("/proc/self/io").unwrap();
        let field = |key: &str| {
            data.lines()
                .find_map(|l| l.strip_prefix(key))
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap()
        };
        Self {
            rchar: field("rchar:"),
            wchar: field("wchar:"),
            reads: field("syscr:"),
            writes: field("syscw:"),
            read_bytes: field("read_bytes:"),
            write_bytes: field("write_bytes:"),
        }
    }
    fn used(self) -> Self {
        let b = Self::sample();
        Self {
            rchar: b.rchar - self.rchar,
            wchar: b.wchar - self.wchar,
            reads: b.reads - self.reads,
            writes: b.writes - self.writes,
            read_bytes: b.read_bytes - self.read_bytes,
            write_bytes: b.write_bytes - self.write_bytes,
        }
    }
}

fn space(path: &Path) -> [u64; 2] {
    let mut out = [0, 0];
    for entry in fs::read_dir(path).unwrap() {
        let file = entry.unwrap();
        let stat = file.metadata().unwrap();
        if stat.is_dir() {
            let nested = space(&file.path());
            out[0] += nested[0];
            out[1] += nested[1];
        } else {
            assert!(stat.is_file());
            out[0] += stat.len();
            out[1] += 512 * stat.blocks();
        }
    }
    out
}

fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}

#[derive(Debug, Serialize, Deserialize)]
struct Metrics {
    setup_us: u64,
    initial: [u64; 2],
    ack_us: u64,
    io: Io,
    manifest: String,
    publication: Publication,
    reply: Option<Vec<Receipt>>,
}

fn die(value: impl Serialize) -> ! {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(&value).unwrap()).unwrap();
    out.flush().unwrap();
    process::abort()
}

fn child(base: &Path, job: Job) -> ! {
    let start = Instant::now();
    let cell = match job {
        Job::Seal(mask) => {
            let mut b = Batch::open(base).unwrap();
            b.interrupt_takeover(mask).unwrap();
            assert_eq!(b.takeover().err(), Some(Failure::Unavailable));
            die("sealed");
        }
        Job::Prepare(c) | Job::Vote(c, ..) | Job::Publish(c) => c,
    };
    let mut b = if base.exists() {
        Batch::open(base).unwrap()
    } else {
        Batch::create(base, cell.mode).unwrap()
    };
    assert_eq!(b.mode(), cell.mode);
    let input = history::intents(b.domain(), cell.width, cell.useful);
    let setup_us = us(start);
    let initial = space(base);
    let io = Io::sample();
    let begin = Instant::now();
    let p = b.prepare(cell.layout, &input).unwrap();
    let manifest = p.description().unwrap();
    match job {
        Job::Prepare(_) => die(manifest),
        Job::Vote(_, wave, mask) => {
            b.interrupt(p, wave, mask).unwrap();
            die(manifest)
        }
        Job::Publish(_) => {
            let (publication, r) = b.publish(p).unwrap();
            let answers = input
                .iter()
                .map(|x| r.retry(x).unwrap().unwrap())
                .collect::<Vec<_>>();
            let ack_us = us(begin);
            let io = io.used();
            assert_eq!(answers.len(), cell.width as usize);
            // Telemetry is not the reply and is never available to the successor.
            let reply = (cell.useful == 1000).then_some(answers);
            die(Metrics {
                setup_us,
                initial,
                ack_us,
                io,
                manifest,
                publication,
                reply,
            });
        }
        Job::Seal(_) => unreachable!(),
    }
}

fn crash(base: &Path, job: Job) -> Vec<u8> {
    let result = Command::new("timeout")
        .args(["-k", "5s", "120s", "prlimit", "--core=0:0", "--"])
        .arg(std::env::current_exe().unwrap())
        .arg("--child")
        .arg(base)
        .arg(serde_json::to_string(&job).unwrap())
        .output()
        .unwrap();
    assert!(
        result.status.signal() == Some(6) || result.status.code() == Some(134),
        "child {job:?}: {} {}",
        result.status,
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(!result.stdout.is_empty());
    result.stdout
}

fn remove(base: &Path, mode: Authority) -> u16 {
    fs::remove_file(base.join("owner-2.pack")).unwrap();
    let missing = match mode {
        Authority::Ordered | Authority::Zones => 448,
        Authority::Grants => 256,
        Authority::Selector => 0,
    };
    for i in 0..9 {
        if missing & (1 << i) != 0 {
            fs::remove_dir_all(base.join(format!("witness-{i}"))).unwrap();
        }
    }
    fs::File::open(base).unwrap().sync_all().unwrap();
    missing
}

#[derive(Debug, Serialize)]
struct Screen {
    dependencies_us: u64,
    required_us: u64,
    budget_us: u64,
    close: bool,
    ready: bool,
    capacity: bool,
    optimistic: bool,
}

fn screen(cell: Cell, p: &Metrics, reopen: u64) -> Screen {
    let mut required_us = 0;
    let mut dependencies_us = 0;
    for wave in &p.publication.waves {
        let mut finishes = wave.work.iter().map(|x| x.finish_us).collect::<Vec<_>>();
        finishes.sort_unstable();
        required_us += finishes[p.publication.threshold - 1];
        dependencies_us += wave.elapsed_us;
    }
    let budget_us = p.publication.cost.useful_bytes * 8 / 1000;
    assert_eq!(
        p.publication.cost.useful_bytes,
        cell.width as u64 * cell.useful as u64
    );
    Screen {
        dependencies_us,
        required_us,
        budget_us,
        close: p.ack_us <= 40000,
        ready: reopen <= 2000000,
        capacity: dependencies_us <= budget_us,
        optimistic: required_us <= budget_us,
    }
}

fn run(cell: Cell) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("domain");
    let telemetry = crash(&root, Job::Publish(cell));
    let sealed = space(&root);
    let missing = remove(&root, cell.mode);
    let depleted = space(&root);
    let io = Io::sample();
    let begin = Instant::now();
    let mut store = Batch::open(&root).unwrap();
    let open_us = us(begin);
    let (takeover, r) = store.takeover().unwrap();
    let mut r = r.unwrap();
    let ready_us = us(begin);
    let recovery_io = io.used();
    let first = Instant::now();
    let initial = r.pin(1).unwrap();
    let point = r.point(&initial, 1, None).unwrap().unwrap();
    let first_us = us(first);
    let post = space(&root);
    let p: Metrics = serde_json::from_slice(&telemetry).unwrap();
    let spec = fs::read_to_string(root.join("enrollment")).unwrap();
    let body = fs::read_to_string(root.join("owner-0.pack")).unwrap();
    assert_eq!(r.through(), cell.width);
    assert_eq!(takeover.head.as_ref(), Some(&p.publication.head));
    assert_eq!(takeover.pack.as_ref(), Some(&p.publication.pack));
    assert_eq!(takeover.interval.missing, missing);
    assert_eq!(takeover.interval.lower, cell.width);
    assert_eq!(
        takeover.applied.replayed,
        if cell.layout == Layout::Full { 0 } else { 8 }
    );
    let input = history::intents(r.domain(), cell.width, cell.useful);
    assert_eq!(point.text.as_ref(), Some(&input[0].puts[0].value));
    if let Some(reply) = &p.reply {
        assert_eq!(
            *reply,
            input
                .iter()
                .map(|x| r.retry(x).unwrap().unwrap())
                .collect::<Vec<_>>()
        );
    }
    let start = Instant::now();
    let audit = history::audit(&mut r, &dir.path().join("child"), &input);
    let check_us = us(start);
    let screen = screen(cell, &p, ready_us);
    println!(
        "roots-case {}",
        serde_json::json!({
            "cell":cell,"spec":spec,"body":body,"worker":p,"sealed":sealed,"depleted":depleted,"post":post,
            "takeover":takeover,"screen":screen,"open_us":open_us,"ready_us":ready_us,
            "recovery_io":recovery_io,"first_us":first_us,"first":initial,"check_us":check_us,
            "audit":audit,"reads":r.reads(),
        })
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let path = args.next().unwrap();
        let job = serde_json::from_str(args.next().unwrap().to_str().unwrap()).unwrap();
        child(Path::new(&path), job)
    }
    interrupted::check();
    let mut modes = [
        Authority::Ordered,
        Authority::Grants,
        Authority::Zones,
        Authority::Selector,
    ];
    for width in [8, 32] {
        for useful in [1000, 500] {
            for layout in [Layout::Full, Layout::Tail] {
                for mode in modes {
                    run(Cell {
                        mode,
                        layout,
                        width,
                        useful,
                    });
                }
                modes.rotate_left(1);
            }
        }
    }
    println!("roots-complete: 32 cases");
}
