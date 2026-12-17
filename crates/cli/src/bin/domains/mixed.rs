use super::*;
use qoredb::{CommitRequest, Mutation, Operation, Selector};
use sha2::{Digest, Sha256};
use std::{sync::Barrier, thread};

const WRITES: u64 = 16;

fn write(i: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("domains-trial-{i}"),
        mutations: vec![Mutation {
            entity: "domains-trial".into(),
            event_time: None,
            operation: Operation::Put {
                payload: format!("{i:04}{}", "x".repeat(508)),
            },
        }],
    }
}

pub(super) fn run(
    store: &mut DomainStore,
    dir: &Path,
    target: usize,
    held: usize,
    mode: &str,
    after: Option<u64>,
    policy: Option<qoredb::CellPolicy>,
) -> Result<Value> {
    if !matches!(
        (mode, after),
        ("on" | "off" | "cells", None) | ("resume" | "raw" | "digest", Some(1..))
    ) || after.is_some_and(|at| at > store.layout().through)
    {
        return Err("expected on, off or resume/raw/digest with a positive extent boundary".into());
    }
    let job = matches!(mode, "raw" | "digest")
        .then(|| flow::Job::new(store, dir, target, held, mode))
        .transpose()?;
    if let Some(at) = after {
        store.check_resume_boundary(at)?;
    }
    let cut = store.reader().pin(None)?;
    let end = store.layout().through;
    if cut.sequence != end + 6
        || store
            .reader()
            .point(cut, "domains-trial", Selector::Latest)?
            .is_some()
    {
        return Err("expected a fresh generated history with six hot positions".into());
    }
    let repairer = store.repairer();
    let gate = Barrier::new(2);
    let clock = Instant::now();
    let mut hash = Sha256::new();
    let mut commits = Vec::new();
    let mut reads = Vec::new();
    let (begin, done, repair, wire) = thread::scope(|scope| -> Result<_> {
        let handle = scope.spawn(|| {
            gate.wait();
            let begin = elapsed(clock);
            let report = (|| -> Result<_> {
                match (&job, after) {
                    (_, None) if mode == "cells" => Ok((
                        json!(
                            repairer.recover_cells(target, policy.ok_or("missing cell policy")?)?
                        ),
                        None,
                    )),
                    (Some(reader), Some(at)) => {
                        let v = reader.run(&repairer, at)?;
                        Ok((json!(v.resume), Some(v.wire)))
                    }
                    (_, Some(at)) => Ok((json!(repairer.resume(target, held, at)?), None)),
                    (_, None) if mode == "on" => {
                        Ok((json!(repairer.repair(target, held, 0, 4096)?), None))
                    }
                    _ => Ok((Value::Null, None)),
                }
            })();
            (begin, elapsed(clock), report)
        });
        gate.wait();
        for i in 0..WRITES {
            let req = write(i);
            let t = elapsed(clock);
            let receipt = store.commit(&req)?;
            commits.push((t, elapsed(clock)));
            if receipt.sequence != cut.sequence + i + 1
                || receipt.store_id != cut.store_id
                || store.commit(&req)? != receipt
            {
                return Err("changed retry during repair".into());
            }
            let t = elapsed(clock);
            let v = probe::point(store, 1 + i * end / WRITES)?;
            reads.push((t, elapsed(clock)));
            probe::add(&mut hash, json!(v))?;
        }
        let (begin, done, out) = handle.join().map_err(|_| "repair worker panicked")?;
        let (repair, wire) = out?;
        Ok((begin, done, repair, wire))
    })?;
    if store
        .reader()
        .point(cut, "domains-trial", Selector::Latest)?
        .is_some()
    {
        return Err("hot append changed the old cut".into());
    }
    let overlap = |rows: &[(u64, u64)]| {
        rows.iter()
            .filter(|(a, b)| mode != "off" && *a < done && *b > begin)
            .count()
    };
    let mut result = json!({"repair":repair,"start_us":begin,"end_us":done,"commits":commits,"reads":reads,
        "overlap_commits":overlap(&commits),"overlap_reads":overlap(&reads),"elapsed_us":elapsed(clock),
        "point_sha256":probe::digest(hash),"through":cut.sequence+WRITES});
    if let Some(wire) = wire {
        result["wire"] = json!(wire);
    }
    Ok(result)
}

pub(super) fn replay(store: &mut DomainStore) -> Result<()> {
    let end = store.layout().through + 6;
    for i in 0..WRITES {
        if store.commit(&write(i))?.sequence != end + i + 1 {
            return Err("restart lost receipt".into());
        }
    }
    if store.reader().pin(None)?.sequence != end + WRITES {
        return Err("restart changed the head".into());
    }
    Ok(())
}
