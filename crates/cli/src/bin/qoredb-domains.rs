//! Physical experiments on private copies of generated grouped histories only.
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
  mixed    TARGET HELD on|off    APPEND 16 test writes with/without concurrent repair";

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
    } else {
        if !matches!(
            (op.as_str(), rest.len()),
            ("probe", 0) | ("repair", 4) | ("return", 1) | ("mixed", 3)
        ) {
            return Err(HELP.into());
        }
        let mut store = DomainStore::open(root, dir, n)?;
        let open_us = elapsed(start);
        let cold = store.io();
        let mut response = json!({"layout":store.layout(),"cold":cold,"open_us":open_us,
            "missing":store.missing(),"map_bytes":store.map_bytes(),"head":store.reader().info()?.head});
        match (op.as_str(), rest) {
            ("probe", []) => response["probe"] = probe::run(&store)?,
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
            ("mixed", [target, held, mode]) => {
                let target = number(target)?;
                let held = number(held)?;
                if target >= n || held >= n || target == held || store.missing() != 1 << held {
                    return Err("mixed requires exactly its held group offline".into());
                }
                response["mixed"] = mixed::run(&mut store, target, held, mode)?;
                drop(store);
                let restart = Instant::now();
                let mut reopened = DomainStore::open(root, dir, n)?;
                response["restart_us"] = json!(elapsed(restart));
                mixed::replay(&mut reopened)?;
                response["probe"] = probe::run(&reopened)?;
            }
            _ => return Err(HELP.into()),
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
