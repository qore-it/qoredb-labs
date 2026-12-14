//! Local marker control only: no distributed order or power-failure claim.
use qoredb_goals::canonical::sha256_hex;
use serde::Serialize;
use serde_json::json;
use std::{
    env,
    error::Error,
    fs::{self, File},
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Instant,
};

const PLAN: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");
const SIZE: usize = 4096;
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

fn ns(t: Instant) -> u64 {
    t.elapsed().as_nanos().try_into().unwrap_or(u64::MAX)
}

fn marker(member: u8, generation: u64) -> [u8; SIZE] {
    let mut block = [0u8; SIZE];
    for (i, word) in block.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let value = (generation << 24) | (u64::from(member) << 16) | i as u64;
        word.copy_from_slice(&value.to_le_bytes());
    }
    block
}

#[derive(Serialize)]
struct Device {
    member: u8,
    generation: u64,
    write_ns: u64,
    service_ns: u64,
}

fn store(file: &File, id: u8, generation: u64) -> Result<Device> {
    let block = marker(id, generation);
    let start = Instant::now();
    file.write_all_at(&block, 0)?;
    let write_ns = ns(start);
    file.sync_data()?;
    Ok(Device {
        member: id,
        generation,
        write_ns,
        service_ns: ns(start),
    })
}

fn verify(path: &Path, id: u8, generation: u64) -> Result<()> {
    let file = File::open(path)?;
    let mut bytes = [0; SIZE];
    file.read_exact_at(&mut bytes, 0)?;
    if file.metadata()?.len() != SIZE as u64 || bytes != marker(id, generation) {
        return Err("marker did not match after reopen".into());
    }
    Ok(())
}

struct Lane {
    path: PathBuf,
    id: u8,
    issue: mpsc::SyncSender<u64>,
    response: mpsc::Receiver<Result<Device>>,
}

fn lane<'s>(scope: &'s thread::Scope<'s, '_>, root: &Path, id: u8) -> Result<Lane> {
    let path = root.join(format!("member-{id}"));
    let file = File::create_new(&path)?;
    store(&file, id, 0)?;
    file.sync_all()?;
    verify(&path, id, 0)?;
    let (issue, next) = mpsc::sync_channel(1);
    let (send, response) = mpsc::sync_channel(1);
    scope.spawn(move || {
        for generation in next {
            if send.send(store(&file, id, generation)).is_err() {
                break;
            }
        }
    });
    Ok(Lane {
        path,
        id,
        issue,
        response,
    })
}

#[derive(Serialize)]
struct Trial {
    sample: usize,
    workers: usize,
    rounds: usize,
    elapsed_ns: u64,
    verify_ns: u64,
    devices: Vec<Device>,
}

fn run(root: &Path) -> Result<Vec<Trial>> {
    fs::create_dir(root)?;
    thread::scope(|scope| {
        let lanes = [lane(scope, root, 0)?, lane(scope, root, 1)?];
        File::open(root)?.sync_all()?;
        let mut cases = [(1, 1), (2, 1), (2, 2), (1, 2)];
        let mut trials = vec![];
        let mut generation = 0;
        for sample in 0..=31 {
            for (workers, rounds) in cases {
                let active = &lanes[..workers];
                let mut devices = Vec::with_capacity(workers * rounds);
                let start = Instant::now();
                for _ in 0..rounds {
                    generation += 1;
                    for worker in active {
                        worker.issue.send(generation)?;
                    }
                    for worker in active {
                        let result = worker.response.recv()??;
                        if result.member != worker.id || result.generation != generation {
                            return Err("misplaced confirmation".into());
                        }
                        devices.push(result);
                    }
                }
                let elapsed_ns = ns(start);
                let check = Instant::now();
                for worker in active {
                    verify(&worker.path, worker.id, generation)?;
                }
                trials.push(Trial {
                    sample,
                    workers,
                    rounds,
                    elapsed_ns,
                    verify_ns: ns(check),
                    devices,
                });
            }
            cases.rotate_left(1);
        }
        Ok(trials)
    })
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [plan, root] = args.as_slice() else {
        return Err("usage: frontier-sync PLAN FRESH".into());
    };
    if fs::read(plan)? != PLAN {
        return Err("expected frozen frontier plan".into());
    }
    let trials = run(Path::new(root))?;
    println!(
        "{}",
        json!({"schema":"qoredb-frontier/sync/v1","plan_sha256":sha256_hex(PLAN),
        "block_bytes":SIZE,"qualification_evidence":false,"trials":trials})
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wrong_member_generation_or_length_is_rejected() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("marker");
        let file = File::create_new(&path).unwrap();
        store(&file, 1, 35).unwrap();
        verify(&path, 1, 35).unwrap();
        assert!(verify(&path, 0, 35).is_err());
        assert!(verify(&path, 1, 34).is_err());
        file.set_len(4097).unwrap();
        assert!(verify(&path, 1, 35).is_err());
    }
}
