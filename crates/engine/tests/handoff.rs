//! Single-host process experiment. See docs/research/handoff-protocol.md.

#[path = "handoff/fixture.rs"]
mod fixture;
#[path = "handoff/pace.rs"]
mod pace;
#[path = "handoff/processes.rs"]
mod processes;
#[path = "handoff/transport.rs"]
mod transport;

use std::path::Path;
use std::time::Instant;

use qoredb::handoff::{Design, Group};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
struct Config {
    design: Design,
    cold: u64,
    idle: u8,
}

#[derive(Debug, Serialize)]
struct Sample {
    ack_us: u64,
    group: Group,
}

fn since(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_micros()).unwrap()
}

fn case(config: Config) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let origin = Instant::now();
    let mut cluster = processes::Cluster::launch(root, config, origin);
    let (pin, history) = fixture::race(&mut cluster, config);
    let trace = pace::exercise(&mut cluster, &pin, history);
    println!(
        "handoff-case {}",
        serde_json::json!({
            "config":config,"pin": pin,"trace":trace,"timeline":cluster.log(),
            "wall_us":since(origin),
        })
    );
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        let role = args.next().unwrap();
        processes::child(Path::new(&root), role.to_str().unwrap());
        return;
    }
    for (i, (cold, idle)) in [(0, 0), (32, 0), (0, 8), (32, 8)].into_iter().enumerate() {
        let mut arms = [Design::Batch, Design::Frontier];
        if i % 2 != 0 {
            arms.reverse();
        }
        for design in arms {
            case(Config { design, cold, idle });
        }
    }
    println!("handoff-complete: 8 cases");
}
