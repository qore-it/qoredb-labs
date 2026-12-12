//! Bounded MS01 mixed serving study for the four-cell parallel matrix.
//!
//! One owner runs a deterministic virtual offered schedule of writes, pinned
//! latest/temporal points, paged range and durable feed catch-up, with an
//! optional serialized audit-page maintenance lane. The report separates
//! offered/attempted/committed work and queue/service/completion time. It makes
//! no network, device, cgroup, compaction or multi-PB claim.

mod mixed_study;

use std::io::Write;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help(&mut std::io::stdout());
        0
    } else {
        match mixed_study::options::Options::parse(&argv) {
            Ok(options) => {
                let mut out = std::io::stdout();
                match mixed_study::study::run(&options, &mut out) {
                    Ok(true) => 0,
                    Ok(false) => 1,
                    Err(message) => {
                        eprintln!("error: {message}");
                        1
                    }
                }
            }
            Err(message) => {
                eprintln!("error: {message}");
                2
            }
        }
    };
    if code != 0 {
        std::process::exit(code);
    }
}

fn print_help(out: &mut dyn Write) {
    let text = r#"usage: qoredb-mixed-study [--initial-mib N] [--initial-batches N]
       [--entities N] [--write-bytes N] [--paced-cycles N] [--burst-cycles N]
       [--paced-interval-us N] [--burst-interval-us N] [--max-backlog N]
       [--max-wall-ms N] [--max-write-bytes N] [--max-evidence-bytes N]
       [--cache-bytes N] [--seed N] [--repeats N] [--base DIR]
       [--cleanup] [--no-evidence] [--pretty]

Run the bounded MS01 mixed serving matrix: Scan vs AllocatorSnapshot crossed
with maintenance audit off vs on, on the same fixed-size initial history and
the same deterministic offered input/arrival plan. One process owns one
writable Store. A virtual FCFS backlog stands in for queued client work; it
does not claim network or concurrent-read scalability.

Each cycle offers one cut pin, one write, one pinned latest point, one pinned
temporal point, one paged range page and one durable feed catch-up page.
With maintenance on, one bounded audit_page runs per cycle in the same owner.
The paced segment feeds declared operation goals; the burst segment exercises
bounded-backlog overflow refusals without changing those goals.

Defaults: --initial-mib 8 --initial-batches 512 --entities 32 --write-bytes 512
--paced-cycles 192 --burst-cycles 24 --paced-interval-us 10000
--burst-interval-us 50 --max-backlog 64 --max-wall-ms 120000
--max-evidence-bytes 16777216 --cache-bytes 67108864 --seed 0x4d53303120261211
--repeats 1 --base /tmp/opencode. Existing cell roots are refused; each cell
creates a fresh store. Measured roots are removed as cells complete. With
--cleanup only evidence files and the workspace created by this invocation are
removed, and only while their identities still match. Without --cleanup the
bounded NDJSON evidence files are retained.

Examples:
  qoredb-mixed-study --initial-mib 1 --initial-batches 64 --entities 8 \
      --paced-cycles 16 --burst-cycles 4 --repeats 2 --cleanup
  cargo run -p qoredb-cli --release --bin qoredb-mixed-study -- \
      --initial-mib 8 --initial-batches 512 --paced-cycles 192 \
      --burst-cycles 24 --repeats 4 --base /tmp/opencode --cleanup --pretty

The report always states claim "none". It measures synthetic offered work with
uncontrolled OS/filesystem caches, logical payload and allocated bytes separate
from missing device/cgroup counters, and refuses to rank a pair whose
correctness, accounting, goals or bounds failed.
"#;
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}
