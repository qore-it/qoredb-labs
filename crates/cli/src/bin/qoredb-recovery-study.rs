//! Matched, product-side durability/recovery study.
//!
//! The study compares the engine's two recovery modes under the same
//! deterministic commit workload, after a clean close and after a SIGKILL that
//! leaves the child holding the writer. It makes no capacity or SLO claim.

mod recovery_study;

use std::io::Write;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = if argv.first().map(String::as_str) == Some("--child") {
        recovery_study::child::run(&argv[1..])
    } else if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help(&mut std::io::stdout());
        0
    } else {
        match recovery_study::options::Options::parse(&argv) {
            Ok(options) => {
                let mut out = std::io::stdout();
                match recovery_study::study::run(&options, &mut out) {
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
    let text = r#"usage: qoredb-recovery-study [--sizes MIB[,MIB...]] [--batches N]
       [--entities N] [--seed N] [--repeats N] [--base DIR]
       [--handshake-timeout-ms N] [--cleanup] [--pretty]

Run a matched Scan vs AllocatorSnapshot durability/recovery study against fresh,
disposable QoreDB stores. Each repeat commits an identical fixed workload to
both recovery modes through the product CLI child process, then measures a clean
close and a real SIGKILL after the last durable commit while the child still
holds the writer. Reopening reports backend, schema and repair-callback timing;
a streaming oracle regenerates and compares the full committed history.

Defaults: --sizes 1,8,64 --batches 256 --entities 32 --seed 104372539625995
--repeats 1 --base /tmp/opencode --handshake-timeout-ms 30000. ROOTs are always
new directories created by the child; existing paths are refused. With --cleanup
only roots created by this invocation are removed, and only when their identity
and sole authority file still match. Without --cleanup the roots are retained.

Mode launch order alternates by repeat inside each clean, SIGKILL and staging
phase. Repeat 0 launches scan then allocator-snapshot; repeat 1 reverses that.
The variants array follows true launch order and each variant carries a stable
name: scan_clean, allocator_snapshot_clean, scan_kill, allocator_snapshot_kill,
scan_staging and allocator_snapshot_staging. The report records repeat_order,
each repeat's launch_order and per-case handshake/wait deadline limits.

Examples:
  qoredb-recovery-study --sizes 1,8,64 --repeats 5 --base /tmp/opencode --cleanup
  qoredb-recovery-study --sizes 1 --batches 16 --entities 16 --repeats 2 --cleanup
  qoredb-recovery-study --sizes 8 --batches 128 --entities 16 --repeats 2 --cleanup
  qoredb-recovery-study --sizes 64 --batches 1024 --entities 16 --repeats 2 \
      --handshake-timeout-ms 90000 --cleanup
  cargo run -p qoredb-cli --release --bin qoredb-recovery-study -- \
      --sizes 1 --batches 8 --entities 8 --repeats 1 --cleanup

The report always states claim "none" and does not qualify a multi-PB baseline,
throughput SLO or device cause. Timings are descriptive and observe uncontrolled
OS page caches.
"#;
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}
