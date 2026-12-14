use std::process::ExitCode;

use qoredb_goals::discovery::{DesignEntry, DesignNote};
use qoredb_goals::synthesis::Counterexample;
use qoredb_goals::{Archive, GoalError};

use super::{Cli, open_existing_archive, print_json, read_bytes, read_json, required};

pub fn frontier_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    use std::{
        fs::File,
        io::{BufWriter, Write},
    };
    let bytes = read_bytes(required(cli, "plan")?)?;
    let mut out = cli
        .flags
        .get("out")
        .map(File::create_new)
        .transpose()?
        .map(BufWriter::new);
    let r = qoredb_goals::frontier_space::study(&bytes, |row| {
        if let Some(file) = out.as_mut() {
            serde_json::to_writer(&mut *file, row)?;
            file.write_all(b"\n")?;
        }
        Ok(())
    })?;
    if let Some(mut file) = out {
        file.flush()?;
    }
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {} designs × {} resource scenarios, planning only",
            r.task.slug(),
            r.designs,
            r.scenarios
        );
        for (i, case) in r.coverage.iter().enumerate() {
            println!(
                "  {case}: any cold fit {}/{}, with ideal cache {}/{}",
                r.any_design_cold[i], r.scenarios, r.any_design_cached[i], r.scenarios
            );
        }
    }
    Ok(if r.any_design_cold[0] > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn weave_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::weave_space::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {} marks including {} restored ({}; planning only)",
            r.task.slug(),
            r.marks.len(),
            r.restored,
            if r.fits { "fits" } else { "blocked" }
        );
    }
    Ok(if r.fits {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn select_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::select_space::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {} event cells, {} switching segments ({}, planning only)",
            r.task.slug(),
            r.cells.len(),
            r.segments.len(),
            if r.fits { "fits" } else { "blocked" }
        );
    }
    Ok(if r.fits {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn edge_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::edge_space::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {} B slot (planning only)",
            r.task.slug(),
            r.record_bytes
        );
        if let Some(p) = &r.best {
            println!(
                "  {} groups, largest record {} B",
                p.masks.len(),
                p.peak_bytes
            );
        } else {
            println!("  no compatible cover");
        }
    }
    Ok(if r.best.is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn field_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::splice::fields::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {} columns covered; {} prior index bytes (planning only)",
            r.task.slug(),
            r.covered,
            r.prior_index_bytes
        );
    }
    Ok(if r.all {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn splice_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::splice::plan::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!("{}: protected edits (planning only)", r.task.slug());
        for row in &r.rows {
            let verdict = if !row.eligible {
                "ineligible"
            } else if row.fits {
                "fits"
            } else {
                "late"
            };
            println!(
                "  page {} B: open {} B, proof {} B, {} ns ({verdict})",
                row.price.page, row.price.opened_bytes, row.price.proof_bytes, row.ready_ns
            );
        }
    }
    Ok(if r.rows.iter().any(|r| r.fits) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn gate_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::gate_space::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: readiness deadline {} ns (planning only)",
            r.task.slug(),
            r.limit_ns
        );
        if let Some(b) = &r.bypass {
            println!("  unsafe: a route omits action {}", b.omitted);
        }
        match &r.best {
            Some(_) if r.unbounded => println!("  fits without a propagation bound"),
            Some(p) => println!("  maximum propagation {} ns", p.propagation_ns),
            None if r.probe.is_none() => println!("  no surviving path"),
            None => println!("  misses even at zero propagation"),
        }
    }
    Ok(if r.admits() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn prefix_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let r = qoredb_goals::prefix_space::search(&read_bytes(required(cli, "plan")?)?)?;
    if cli.json {
        print_json(&r)?;
    } else {
        println!(
            "{}: {:?} (finite calendar, not qualification)",
            r.task.slug(),
            r.mode
        );
        match &r.maximum {
            Some(s) => println!(
                "  maximum {} ns, {} waves, {} ns overlapped, {} B peak",
                s.step_ns,
                s.waves.len(),
                s.overlap_ns,
                s.peak_bytes
            ),
            None => println!("  impossible even at zero fixed delay"),
        }
        println!(
            "  {} ns probe: {}",
            r.probe_ns,
            if r.probe.is_some() { "fits" } else { "miss" }
        );
    }
    Ok(if r.probe.is_some() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn read_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let bytes = read_bytes(required(cli, "plan")?)?;
    let report = qoredb_goals::read_space::search(&bytes)?;
    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: any {} nodes, {} bases checked (planning only)",
            report.task.slug(),
            report.required,
            report.bases
        );
        for loss in &report.losses {
            let n = loss.reads.iter().flatten().count();
            let exact = loss.reads.iter().flatten().filter(|r| r.exact()).count();
            println!(
                "  outage {:#x}: {n}/{} readable, {exact} proven minima",
                loss.missing,
                loss.reads.len()
            );
        }
    }
    Ok(if report.losses.iter().any(|l| l.ambiguity.is_some()) {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}

pub fn repair_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let bytes = read_bytes(required(cli, "plan")?)?;
    let report = qoredb_goals::repair_space::search(&bytes)?;
    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: {} data packets; any two zones recover: {} (finite model only)",
            report.task.slug(),
            report.data_packets,
            report.any_two
        );
        for loss in &report.losses {
            let best = loss
                .frontier
                .iter()
                .map(|f| f.counts.iter().sum::<u8>())
                .min();
            match best {
                Some(n) => println!("  zone {}: minimum {n} raw packets", loss.lost),
                None => println!("  zone {}: repair impossible", loss.lost),
            }
        }
    }
    Ok(if report.any_two {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn envelope(cli: &Cli) -> Result<ExitCode, GoalError> {
    let bytes = read_bytes(required(cli, "plan")?)?;
    let report = qoredb_goals::envelope::search(&bytes)?;
    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: probe {} ns (finite schedule, not qualification)",
            report.task.slug(),
            report.probe_ns
        );
        for (label, result) in [("fixed tickets", &report.ticket), ("merge", &report.merge)] {
            match result {
                Some(s) => println!(
                    "  {label}: up to {} ns, {} waves, peak {} pending bytes",
                    s.step_ns,
                    s.waves.len(),
                    s.peak_bytes
                ),
                None => println!("  {label}: impossible even at zero fixed delay"),
            }
        }
        match report.min_hold_bytes {
            Some(n) => println!("  merge at probe requires at least {n} pending bytes"),
            None => println!("  no buffer can meet the probe"),
        }
    }
    Ok(
        if report.merge.is_some_and(|s| s.step_ns >= report.probe_ns) {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(3)
        },
    )
}

pub fn release_space(cli: &Cli) -> Result<ExitCode, GoalError> {
    let plan = read_bytes(required(cli, "plan")?)?;
    let report = qoredb_goals::release_space::search(&plan)?;
    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: {} positions required per cycle (necessary bound, not qualification)",
            report.task.slug(),
            report.required_positions
        );
        for row in &report.layouts {
            println!(
                "  {}: healthy {}, guaranteed {}, count-only {}, {}",
                row.name,
                row.healthy,
                row.guaranteed,
                row.count_guaranteed,
                if row.meets {
                    "not ruled out"
                } else {
                    "ruled out"
                }
            );
        }
    }
    Ok(if report.layouts.iter().any(|l| l.meets) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

pub fn synthesize(cli: &Cli) -> Result<ExitCode, GoalError> {
    let target = read_bytes(required(cli, "target")?)?;
    let channels = read_bytes(required(cli, "channels")?)?;
    let report = qoredb_goals::synthesis::synthesize(&target, &channels)?;
    if cli.json {
        print_json(&report)?;
    } else {
        println!(
            "{}: {} worlds, {} of {} subsets distinguish the required outcomes (not qualification)",
            report.task.slug(),
            report.worlds,
            report.separating_subsets,
            report.subsets
        );
        for control in &report.controls {
            match &control.counterexample {
                Some(example) => explain(&control.name, example),
                None => println!("  {}: distinguished on this input", control.name),
            }
        }
        for set in &report.minimal_sets {
            println!("  minimal: {}", set.join(", "));
        }
        if let Some(example) = &report.impossible {
            explain("no solution", example);
        }
    }
    Ok(if report.impossible.is_some() {
        ExitCode::from(3)
    } else {
        ExitCode::SUCCESS
    })
}

fn explain(name: &str, example: &Counterexample) {
    let condition = if example.lost.is_empty() {
        "without any additional loss".into()
    } else {
        format!("after losing {}", example.lost.join(", "))
    };
    println!(
        "  {name}: cannot distinguish {} from {} {condition}",
        example.worlds[0], example.worlds[1]
    );
}

pub fn record(cli: &Cli) -> Result<ExitCode, GoalError> {
    let note: DesignNote = read_json(required(cli, "decision")?)?;
    let plan = read_bytes(required(cli, "plan")?)?;
    let evidence = read_bytes(required(cli, "evidence")?)?;
    note.check_inputs(&plan, &evidence)?;
    let mut archive = if note.revisit.is_some() {
        open_existing_archive(cli)?
    } else {
        Archive::open_or_init(required(cli, "archive")?)?
    };
    let entry = archive.record_design(note, &plan, &evidence)?;
    if cli.json {
        print_json(&entry)?;
    } else {
        show(&entry);
    }
    Ok(ExitCode::SUCCESS)
}

pub fn list(cli: &Cli) -> Result<ExitCode, GoalError> {
    let task = cli.flags.get("task");
    let family = cli.flags.get("failure-family");
    let entries: Vec<_> = open_existing_archive(cli)?
        .designs()?
        .into_iter()
        .filter(|entry| {
            task.is_none_or(|t| *t == entry.note.task.task)
                && family.is_none_or(|f| *f == entry.note.task.failure_family)
        })
        .collect();
    if cli.json {
        print_json(&entries)?;
    } else if entries.is_empty() {
        println!("no design decisions in this scope");
    } else {
        for entry in &entries {
            show(entry);
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn show(entry: &DesignEntry) {
    let note = &entry.note;
    println!(
        "{} {} {:?} (not promotion evidence)",
        entry.run_id,
        note.task.slug(),
        note.disposition
    );
    println!("  Hypothesis: {}", note.hypothesis);
    println!("  Control: {}", note.change.strongest_control);
    println!("  Finding: {}", note.finding);
    println!("  Reopen only if: {}", note.reopen_if);
}
