#![recursion_limit = "256"]

//! Paired SQL-free audit-worker study.
//!
//! Runs the same time-scheduled foreground workload with the same audit lease
//! driven inline or handed to the optional separate `AuditLane`. Measures the
//! audit state at the end of the foreground window before any drain, verifies
//! the resulting store independently of the lane, and makes no device, SLO or
//! production claim.

mod audit_study;

use std::io::Write;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let code = if argv.iter().any(|arg| arg == "--help" || arg == "-h") {
        print_help(&mut std::io::stdout());
        0
    } else {
        match audit_study::options::Options::parse(&argv) {
            Ok(options) => {
                let mut out = std::io::stdout();
                match audit_study::study::run(&options, &mut out) {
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
    let text = r#"usage: qoredb-audit-study [--initial-transactions N]
       [--payload-bytes N] [--entities N] [--paced-cycles N]
       [--paced-interval-us N] [--audit-rows N] [--audit-interval-us N]
       [--max-wall-ms N] [--max-write-bytes N] [--max-client-ops N]
       [--max-evidence-bytes N] [--cache-bytes N] [--seed N] [--repeats N]
       [--base DIR] [--cleanup] [--no-evidence] [--pretty]
       [--write-diagnostic] [--sync-load-diagnostic]

Run the paired audit study: Scan vs AllocatorSnapshot crossed with inline vs
separate audit, on the same deterministic synthetic history and the same
wall-clock-scheduled foreground plan. Each cycle offers one write, one pinned
latest point, one bounded range page and one durable feed page. The initial
audit debt is the seeded cut with audited_through 0 in both arms; every commit
ACK publishes its cut to the lane.

The inline arm drives the same AuditReader page budget and minimum page-start
interval on the foreground thread. The separate arm hands the lease to
qoredb::AuditLane. Completion p99 is measured from each operation's offered
instant to the end of its product call; audit pages, seeding, oracle work and
publish bookkeeping are not p99 samples. The audit snapshot is the first action
after the last handled foreground operation of the configured window, before
evidence flush, stop or oracle. Post-stop state is retained separately and is
never credited.

Each raw per-operation row records the offered, product-start and product-end
monotonic stamps relative to the window epoch, so offered-to-end latency is
separable from offer-to-start queueing and the product call span. A write row
also binds the engine writer-acquire and durable-commit phase samples to its
receipt sequence; it records no payload. Audit progress is sampled at the window
epoch, after every handled operation and at the frozen window end. audit.debt_age
reports the exact end-of-window oldest-unverified age and the peak of those
sampled ages as discrete lower bounds, with the sample count and largest sample
spacing. Window start/end SystemTime stamps are coarse diagnostics for aligning
a separate traced control; their span difference is reported as uncertainty and
never changes the horizon, ACK, sample or debt clock.

The post-window oracle is independent of the lane: full feed order, request
identity, entity, effective time, payload, store identity, the canonical input
digest, every ACK sequence, every pinned latest point, the full bounded range
and the audit-view totals. A pair is compared only when both cells are bounded,
oracle-passing, error-free and share the repeat input digest.

With --write-diagnostic the command runs a controlled durable-write diagnostic
instead of the default four-arm matrix: Scan and AllocatorSnapshot crossed with
inline, separate and off audit. The off arm takes no AuditReader lease and runs
no audit page or worker in the measured window. It observes only monotonically
published committed cuts with audited_through, pages, events, decoded bytes and
service at zero, samples the resulting debt, and runs the same post-window
oracle. The diagnostic emits schema "qoredb-write-study/v1", claim "none",
promotion_eligible false, maintenance_equivalent false and rankable false. Its
comparisons are never ranked, and audit-off is never accepted as equivalent
maintenance or passed to a production gate. Lane groups rotate by repeat modulo
3 and mode order swaps inside each pair on odd repeats.

With --sync-load-diagnostic (mutually exclusive with --write-diagnostic) the
command runs four audit-off cells: Scan and AllocatorSnapshot crossed with a
sidecar load arm off/on. Both arms prepare and sync the same owned 64 MiB
pre-sized file outside the measured window; the on arm starts one separate
thread that overwrites 256 KiB blocks in a fixed ring and syncs each, on
absolute 8 ms offer slots from the measured epoch, skipping missed slots. Load
is capped at 2048 offers (512 MiB). Admission stops at the nominal window span
or an earlier foreground terminal; an in-flight sync may finish but completion
after the horizon is reported separately and never credited. The off arm starts
no writer and reports zero actual load work while retaining sidecar prep
identity. Both arms use the same post-window oracle. The report schema is
"qoredb-sync-load-study/v1" with claim "none", promotion_eligible false and
rankable false. Load prep finishes before window.start_unix_ns and both arms use
the same monotonic window epoch.

Defaults: --initial-transactions 256 --payload-bytes 32768 --entities 32
--paced-cycles 192 --paced-interval-us 4000 --audit-rows 32
--audit-interval-us 8000 --repeats 4 --max-write-bytes 67108864
--max-client-ops 100000 --max-evidence-bytes 4194304 --cache-bytes 67108864
--seed 0x4155444954202611 --base /tmp/opencode. With no --max-wall-ms the bound
is derived from the declared plan (seed allowance + twice the offered plan span
+ oracle allowance + 30 s) and applied separately to seeding, the foreground
window and the oracle.

The 8 MiB profile is 256 seed transactions x 32 KiB; the 64 MiB profile is 2048
seed transactions x 32 KiB. Both use 192 paced cycles and four matched repeats.
Measured cell roots are removed as each cell completes; --cleanup removes only
the evidence files and workspace captured by this invocation, and only while
their identities still match.

The A04 observer profile is 2048 seed transactions x 32 KiB (64 MiB), 1024 paced
cycles (4096 offered operations), 4 ms between operations, 32-row audit pages
every 8 ms, four repeats and a 16 MiB evidence bound:
  qoredb-audit-study --initial-transactions 2048 --payload-bytes 32768 \
      --entities 32 --paced-cycles 1024 --paced-interval-us 4000 \
      --audit-rows 32 --audit-interval-us 8000 --repeats 4 \
      --max-evidence-bytes 16777216 --base /tmp/opencode > audit-a04.json

The three-repeat controlled-write diagnostic uses the same A04 geometry with
--write-diagnostic:
  qoredb-audit-study --write-diagnostic --initial-transactions 2048 \
      --payload-bytes 32768 --entities 32 --paced-cycles 1024 \
      --paced-interval-us 4000 --audit-rows 32 --audit-interval-us 8000 \
      --repeats 3 --max-evidence-bytes 16777216 --max-wall-ms 98488 \
      --base /tmp/opencode > write-diag.json

The four-repeat controlled sync-load study uses the same A04 geometry with
--sync-load-diagnostic:
  qoredb-audit-study --sync-load-diagnostic --initial-transactions 2048 \
      --payload-bytes 32768 --entities 32 --paced-cycles 1024 \
      --paced-interval-us 4000 --audit-rows 32 --audit-interval-us 8000 \
      --repeats 4 --max-evidence-bytes 16777216 --max-wall-ms 98488 \
      --base /tmp/opencode > sync-load.json

Examples:
  qoredb-audit-study --initial-transactions 16 --payload-bytes 4096 \
      --entities 4 --paced-cycles 12 --paced-interval-us 4000 \
      --audit-rows 4 --audit-interval-us 2000 --repeats 1 \
      --base /tmp/opencode --cleanup --pretty
  target/release/qoredb-audit-study --initial-transactions 256 \
      --payload-bytes 32768 --entities 32 --paced-cycles 192 \
      --repeats 4 --base /tmp/opencode > audit-8.json
  target/release/qoredb-audit-study --initial-transactions 2048 \
      --payload-bytes 32768 --entities 32 --paced-cycles 192 \
      --repeats 4 --base /tmp/opencode > audit-64.json

The report states schema "qoredb-audit-study/v1" and claim "none". It reports
synthetic offered work under uncontrolled OS/filesystem caches, and refuses to
rank a pair whose correctness, accounting, audit state or bounds failed. It
makes no device, SLO, production or multi-PB claim, and never interprets p99 as a
production latency.
"#;
    let _ = out.write_all(text.as_bytes());
    let _ = out.flush();
}
