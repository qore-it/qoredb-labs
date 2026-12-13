//! Three-process branch and ranked-search comparison.
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "branches/processes.rs"]
mod processes;
#[path = "branches/scenario.rs"]
mod scenario;
#[path = "branches/screen.rs"]
mod screen;
#[path = "handoff/transport.rs"]
mod transport;

use qoredb::handoff::branches::*;
use std::path::Path;
use std::time::Instant;

use oracle::Oracle;
use processes::{Call, Client, Cluster, Reply};

fn micros(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}

fn doc(key: u8, time: i64, body: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(body.into()),
    }
}

fn red() -> Query {
    Query {
        select: Select::Latest,
        start: 0,
        end: 255,
        text: Some("red".into()),
    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        processes::child(Path::new(&root), args.next().unwrap().to_str().unwrap());
        return;
    }
    let mut plans = [Plan::Delta, Plan::Roots, Plan::Adaptive];
    for plan in plans {
        scenario::exercise(plan);
    }
    for children in [2, 6] {
        for keys in [1, 6] {
            for reads in [1, 6] {
                for plan in plans {
                    screen::measure(plan, children, keys, reads);
                }
                plans.rotate_left(1);
            }
        }
    }
    println!("branches-complete: 3 histories, 24 cells");
}
