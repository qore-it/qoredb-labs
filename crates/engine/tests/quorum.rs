//! Quorum 009. Fault injection only touches the disposable per-cell fixture.
#[path = "quorum/answers.rs"]
mod answers;
#[path = "quorum/cluster.rs"]
mod cluster;
#[path = "branches/oracle.rs"]
mod oracle;
#[path = "quorum/scenario.rs"]
mod scenario;
#[path = "handoff/transport.rs"]
mod transport;

use qoredb::quorum::{Boundary, Design};
use serde::Serialize;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Serialize)]
enum Loss {
    Publisher,
    Payload,
}

#[derive(Clone, Copy, Debug, Serialize)]
struct Cell {
    design: Design,
    loss: Loss,
    boundary: Boundary,
    cold: u64,
}

fn micros(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("--child")) {
        let root = args.next().unwrap();
        cluster::child(Path::new(&root), args.next().unwrap().to_str().unwrap());
        return;
    }
    let mut designs = [Design::Complete, Design::Detached, Design::Participant];
    for cold in [0, 16] {
        for loss in [Loss::Publisher, Loss::Payload] {
            for boundary in [Boundary::Accepted, Boundary::Applied] {
                for design in designs {
                    scenario::run(Cell {
                        design,
                        cold,
                        loss,
                        boundary,
                    });
                }
                designs.rotate_left(1);
            }
        }
    }
    println!("quorum-complete: 24 cases");
}
