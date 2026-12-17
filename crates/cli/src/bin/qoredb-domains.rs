//! Physical experiments on private copies of generated grouped histories only.
#[path = "domains/cells.rs"]
mod cells;
#[path = "domains/flow.rs"]
mod flow;
#[path = "domains/mixed.rs"]
mod mixed;
#[path = "domains/probe.rs"]
mod probe;

use qoredb::DomainStore;
use serde_json::{Value, json};
use std::{env, error::Error, fs, path::Path, process::ExitCode, time::Instant};

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

const HELP: &str = "qoredb-domains COMMAND CATALOG MEDIA GROUPS [ARGS]
Experimental: use disposable, private copies of a closed bench-extent run only.
GROUPS: 4, 5 or 6. Commands:
  build    SOURCE_CODE    create MEDIA from a grouped coded prefix
  probe                   check generated points, ordered feed and logical audit
  repair   TARGET HELD AFTER EXTENTS   renew complete extents from surviving groups
  return   GROUP           check every piece in one restored group
  mixed    TARGET HELD on|off    APPEND 16 test writes with/without concurrent repair
  enroll                   certify all media into this private catalog
  indexed-probe GENERATION
  indexed-repair GENERATION TARGET HELD AFTER EXTENTS
  indexed-resume GENERATION TARGET HELD AFTER
  indexed-flow GENERATION TARGET HELD AFTER raw|digest  (four groups)
  indexed-return GENERATION GROUP
  indexed-mixed GENERATION TARGET HELD on|off|resume|raw|digest [AFTER]
  cell-build GENERATION LANES DESTINATION  split a complete 4/2 binding
  cell-probe GENERATION LANES
  cell-sweep GENERATION LANES TARGET EXTENTS [IDLE_BPS BUSY_BPS]
  cell-patrol GENERATION LANES [IDLE_BPS BUSY_BPS]
  cell-watch GENERATION LANES INTERVAL_MS [IDLE_BPS BUSY_BPS]  observe two automatic sweeps
  cell-survey GENERATION LANES HINT_MASK  check first-extent names and lengths
  cell-priority GENERATION LANES HINT_MASK [IDLE_BPS BUSY_BPS]  urgent then all attached
  cell-mixed GENERATION LANES TARGET IDLE_BPS BUSY_BPS
  cell-return GENERATION LANES GROUP
  pack-enroll                enroll 4/2 media with authenticated container offsets
  pack-generation CATALOG    recover the GENERATION:ROOT token
  pack-build TOKEN LANES stripe|range DESTINATION
  pack-patch TOKEN LANES stripe|range TARGET  verified private-clone repair with fallback
  pack-probe|sweep|patrol|watch|survey|priority|mixed|return TOKEN LANES stripe|range [cell arguments]
  generation CATALOG       inspect an interrupted enrollment
  revoke CATALOG GENERATION   remove that generation from an offline catalog";

fn number(text: &str) -> Result<usize> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err("expected an unsigned integer".into());
    }
    Ok(text.parse()?)
}

fn elapsed(start: Instant) -> u64 {
    start.elapsed().as_micros() as u64
}

fn cpu_ticks() -> Result<u64> {
    let stat = fs::read_to_string("/proc/self/stat")?;
    let mut data = stat
        .rsplit_once(')')
        .ok_or("missing Linux process fields")?
        .1
        .split_whitespace();
    let user: u64 = data.nth(11).ok_or("missing user time")?.parse()?;
    let sys: u64 = data.next().ok_or("missing system time")?.parse()?;
    Ok(user + sys)
}

fn peak_kib() -> Result<u64> {
    let status = fs::read_to_string("/proc/self/status")?;
    let high = status
        .lines()
        .find_map(|line| line.strip_prefix("VmHWM:"))
        .ok_or("missing peak RSS")?;
    Ok(high
        .trim()
        .strip_suffix(" kB")
        .ok_or("unknown RSS units")?
        .parse()?)
}

fn run(args: &[String]) -> Result<Value> {
    if let [op, catalog] = args
        && op == "pack-generation"
    {
        return Ok(json!({"command":op,"token":DomainStore::pack_generation(Path::new(catalog))?}));
    }
    if let [op, catalog] = args
        && op == "generation"
    {
        return Ok(json!({"command":op,"generation":DomainStore::generation(Path::new(catalog))?}));
    }
    if let [op, catalog, generation] = args
        && op == "revoke"
    {
        DomainStore::revoke(Path::new(catalog), generation)?;
        return Ok(json!({"command":op,"revoked":generation}));
    }
    let [op, catalog, media, n, rest @ ..] = args else {
        return Err(HELP.into());
    };
    let (root, dir) = (Path::new(catalog), Path::new(media));
    let n = number(n)?;
    if !(4..=6).contains(&n) {
        return Err("groups must be 4, 5 or 6".into());
    }
    let before = cpu_ticks()?;
    let start = Instant::now();
    let mut answer = if op == "build" {
        let [source] = rest else {
            return Err(HELP.into());
        };
        let build = DomainStore::build(root, Path::new(source), dir, n)?;
        json!({"build":build})
    } else if matches!(op.as_str(), "enroll" | "pack-enroll") && rest.is_empty() {
        let path = root.join("store.qdb");
        let initial = path.metadata()?.len();
        let mut store = DomainStore::open(root, dir, n)?;
        let cold = store.io();
        let result = if op == "enroll" {
            store.enroll()?
        } else {
            store.enroll_packed()?
        };
        drop(store);
        let mut out = json!({"enrollment":result,"cold":cold,"initial_bytes":initial,"final_bytes":path.metadata()?.len()});
        if let Some(pack) = &result.packed {
            out["token"] = json!(format!("{}:{}", result.generation, pack.root));
        }
        out
    } else if let Some(action) = op
        .strip_prefix("cell-")
        .or_else(|| op.strip_prefix("pack-"))
    {
        if n != 4 {
            return Err("cells require four groups".into());
        }
        cells::run(action, root, dir, rest, start, op.starts_with("pack-"))?
    } else {
        let (action, generation, rest) = if let Some(action) = op.strip_prefix("indexed-") {
            let [generation, rest @ ..] = rest else {
                return Err(HELP.into());
            };
            if generation.len() != 64 || !generation.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("invalid generation".into());
            }
            (action, Some(generation), rest)
        } else {
            (op.as_str(), None, rest)
        };
        if !matches!(
            (action, rest.len()),
            ("probe", 0) | ("repair", 4) | ("return", 1) | ("mixed", 3)
        ) && !(generation.is_some()
            && matches!((action, rest.len()), ("resume", 3) | ("mixed" | "flow", 4)))
        {
            return Err(HELP.into());
        }
        let open = || match generation {
            Some(token) => DomainStore::open_indexed(root, dir, n, token),
            None => DomainStore::open(root, dir, n),
        };
        let mut store = open()?;
        let open_us = elapsed(start);
        let cold = store.io();
        let mut response = json!({"layout":store.layout(),"cold":cold,"open_us":open_us,
            "missing":store.missing(),"map_bytes":store.map_bytes(),"head":store.reader().info()?.head});
        if let Some(token) = generation {
            response["generation"] = json!(token);
            response["open_directory"] = json!(store.directory_io());
        }
        match (action, rest) {
            ("probe", []) => response["probe"] = probe::run(&store)?,
            ("flow", [target, held, after, mode]) => {
                let job = flow::Job::new(&store, dir, number(target)?, number(held)?, mode)?;
                response["flow"] = json!(job.run(&store.repairer(), number(after)? as u64)?);
            }
            ("resume", [target, held, after]) => {
                response["resume"] = json!(store.repairer().resume(
                    number(target)?,
                    number(held)?,
                    number(after)? as u64
                )?);
            }
            ("repair", [target, held, after, limit]) => {
                response["repair"] = json!(store.repairer().repair(
                    number(target)?,
                    number(held)?,
                    number(after)? as u64,
                    number(limit)?
                )?);
            }
            ("return", [target]) => {
                response["return"] =
                    json!(store.repairer().check_group(number(target)?, 0, 4096)?);
            }
            ("mixed", [target, held, mode, more @ ..]) => {
                let target = number(target)?;
                let held = number(held)?;
                if target >= n || held >= n || target == held || store.missing() != 1 << held {
                    return Err("mixed requires exactly its held group offline".into());
                }
                let after = more
                    .first()
                    .map(|s| number(s).map(|n| n as u64))
                    .transpose()?;
                response["mixed"] = mixed::run(&mut store, dir, target, held, mode, after, None)?;
                if generation.is_some() {
                    response["mixed_directory"] = json!(store.directory_io());
                }
                drop(store);
                let restart = Instant::now();
                store = open()?;
                response["restart_us"] = json!(elapsed(restart));
                mixed::replay(&mut store)?;
                response["probe"] = probe::run(&store)?;
            }
            _ => return Err(HELP.into()),
        }
        if generation.is_some() {
            response["directory"] = json!(store.directory_io());
        }
        response
    };
    answer["command"] = json!(op);
    answer["elapsed_us"] = json!(elapsed(start));
    answer["cpu_ticks"] = json!(cpu_ticks()?.saturating_sub(before));
    answer["peak_kib"] = json!(peak_kib()?);
    answer["schema"] = json!("qoredb/domain-experiment/v1");
    Ok(answer)
}

fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [op, root, target, mode] = args.as_slice()
        && op == "--target-reader"
    {
        return match flow::serve(Path::new(root), target, mode) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("target reader: {e}");
                ExitCode::FAILURE
            }
        };
    }
    if matches!(args.as_slice(),[flag] if flag=="--help" || flag=="-h") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("qoredb-domains: {e}");
            ExitCode::FAILURE
        }
    }
}
