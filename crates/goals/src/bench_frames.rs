//! Paired independent points against identical immutable objects and two closed catalogs.
use crate::bench_server::frame_inventory as inventory;
#[cfg(test)]
mod tests;

use crate::{
    Cli,
    bench_partition::tier::TierPlan,
    bench_server::{
        fresh_work,
        matched::{Case, Result, ensure, micros},
        number, placement,
        process::{Service, ServiceOptions},
        protocol::{Connection, Partition, StoreId, Tier},
        replay::matches_point,
        report::{LatencyRow, summarize},
        workload::{SEED, Workload},
    },
    check_store::{
        process::sha256_file,
        tier,
        tier_read::{Status, proof_bytes},
    },
    print_json, required,
};
use inventory::Inventory;
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

pub(super) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "operations",
    "payload-bytes",
    "partition-rows",
    "repetitions",
];

#[derive(Serialize)]
struct Sample {
    repetition: usize,
    mode: &'static str,
    open_us: u64,
    points: LatencyRow,
    read_bytes: u64,
    proof_bytes: u64,
    audit_and_replay_bytes: u64,
    catalog_bytes: u64,
    allocated_catalog_bytes: u64,
}

#[derive(Serialize)]
struct Setup {
    inventory: Inventory,
    catalog_sha256: String,
    different_filesystem: bool,
    build_us: u64,
    build: Status,
}

struct Study<'a> {
    case: &'a Case<Partition>,
    id: StoreId,
    objects: PathBuf,
}

fn until(deadline: Instant) -> Result<()> {
    ensure(
        Instant::now() < deadline,
        "frame benchmark maintenance deadline",
    )?;
    std::thread::sleep(Duration::from_millis(5));
    Ok(())
}

impl Study<'_> {
    fn start(
        &self,
        root: &Path,
        name: &str,
        mode: &str,
        paused: bool,
        seal: bool,
    ) -> Result<(Service, Connection)> {
        let options = ServiceOptions {
            group_size: 1,
            serial: false,
            max_clients: 4,
            maintenance: None,
            partition: seal.then(|| self.case.policy.clone()),
            tier: Some((
                self.objects.clone(),
                Tier {
                    interval_ms: if paused { 25 } else { 1 },
                    paused,
                },
            )),
            tier_read: Some(mode.into()),
        };
        let service = Service::start(
            self.case.bin.path(),
            root,
            &self.case.sockets.socket(name)?,
            options,
            &self.case.dir.join(format!("{name}.log")),
            self.case.deadline,
        )?;
        ensure(
            service.ready().store_id == self.id,
            "wrong frame benchmark store",
        )?;
        let connection = Connection::connect(service.socket(), self.case.deadline)?;
        Ok((service, connection))
    }

    fn setup(&self) -> Result<Setup> {
        let control = self.case.dir.join("source");
        let candidate = self.case.dir.join("indexed");
        let (mut server, mut c) = self.start(&control, "place", "whole", false, true)?;
        let deadline = self
            .case
            .deadline
            .min(Instant::now() + Duration::from_secs(120));
        let (seal, external) = loop {
            let seal = placement::Status::parse(c.call(json!({"op":"partitions"}))?)?;
            let external = tier::Status::parse(c.tier()?)?;
            ensure(
                seal.options.as_ref() == Some(&self.case.policy)
                    && seal.head == self.case.plan.operations as u64
                    && seal.store_id == self.id.0
                    && external.store_id == self.id.0
                    && external.head == seal.head,
                "placement setup changed the seed or policy",
            )?;
            if !seal.pending && !external.pending {
                break (seal, external);
            }
            until(deadline)?;
        };
        ensure(
            seal.through > 0
                && seal.through == external.through
                && seal.partitions == external.partitions
                && seal.packed_frame_bytes == external.frame_bytes
                && external.written_bytes == external.file_bytes
                && external.reused_bytes == 0,
            "tier did not receive the complete sealed prefix",
        )?;
        let status = Status::parse(c.tier_reads()?)?;
        ensure(
            status.through == 0
                && status.proof_bytes == 0
                && status.external_through == seal.through
                && status.mode == "whole",
            "control started with frame proofs",
        )?;
        self.case.stop(&mut server, &mut c)?;
        drop(server);
        let inv = inventory::inspect(&self.objects, self.id, self.case.plan.operations)?;
        ensure(
            inv.ranges == seal.partitions
                && inv.transactions == seal.through
                && inv.object_bytes == external.file_bytes
                && inv.frame_bytes == seal.packed_frame_bytes,
            "observed objects differ from sealed prefix",
        )?;

        fs::create_dir(&candidate)?;
        let original = control.join("store.qdb");
        let copy = candidate.join("store.qdb");
        let source = sha256_file(&original)?;
        fs::copy(&original, &copy)?;
        ensure(source == sha256_file(&copy)?, "pre-index catalogs differ")?;
        let start = Instant::now();
        let (mut builder, mut admin) = self.start(&candidate, "build", "frame", false, false)?;
        let deadline = self
            .case
            .deadline
            .min(Instant::now() + Duration::from_secs(120));
        let mut previous = 0;
        let build = loop {
            let s = self.status(&mut admin, "frame", &inv)?;
            ensure(s.through >= previous, "frame index rewound")?;
            previous = s.through;
            if !s.pending {
                break s;
            }
            until(deadline)?;
        };
        let build_us = micros(start);
        ensure(
            build.through == inv.transactions
                && build.built_ranges == inv.ranges
                && build.built_transactions == inv.transactions
                && build.backfill_bytes == inv.object_bytes
                && build.whole_bytes == inv.object_bytes
                && build.whole_reads == inv.ranges
                && build.frame_reads == 0,
            "backfill did not read each existing range exactly once",
        )?;
        self.case.stop(&mut builder, &mut admin)?;
        Ok(Setup {
            catalog_sha256: source.0,
            different_filesystem: original.metadata()?.dev() != self.objects.metadata()?.dev(),
            inventory: inv,
            build,
            build_us,
        })
    }

    fn status(&self, c: &mut Connection, mode: &str, inv: &Inventory) -> Result<Status> {
        let s = Status::parse(c.tier_reads()?)?;
        ensure(
            s.store_id == self.id.0
                && s.mode == mode
                && s.head == self.case.plan.operations as u64
                && s.external_through == inv.transactions
                && s.external_ranges == inv.ranges,
            "frame benchmark changed store or coverage",
        )?;
        Ok(s)
    }

    fn measure(&self, repetition: usize, mode: &'static str, inv: &Inventory) -> Result<Sample> {
        let frame = mode == "frame";
        let root = self.case.dir.join(if frame { "indexed" } else { "source" });
        let (mut server, mut c) =
            self.start(&root, &format!("r{repetition}-{mode}"), mode, true, false)?;
        let open_us = server.readiness().as_micros() as u64;
        let pin = c.pin(Some(inv.transactions))?;
        ensure(
            pin.store_id == self.id
                && pin.branch_id == self.id
                && pin.branch == "main"
                && pin.sequence == inv.transactions,
            "wrong benchmark cut",
        )?;
        let mut prior = self.status(&mut c, mode, inv)?;
        let coverage = if frame { inv.transactions } else { 0 };
        let proof_size = if frame {
            proof_bytes(inv.ranges, inv.transactions)
        } else {
            Some(0)
        };
        ensure(
            !prior.pending
                && prior.through == coverage
                && Some(prior.proof_bytes) == proof_size
                && prior.built_ranges == 0
                && prior.whole_reads == 0
                && prior.frame_reads == 0,
            "wrong proof coverage or charged work at restart",
        )?;
        let mut times = Vec::with_capacity(inv.sizes.len());
        for (i, &(selected, whole)) in inv.sizes.iter().enumerate().rev() {
            let key = self.case.plan.entity(0, i);
            let start = Instant::now();
            let result = c.point(&pin, &key)?;
            times.push(micros(start));
            ensure(
                result.is_some_and(|v| {
                    matches_point(
                        &v,
                        self.id,
                        i as u64 + 1,
                        &key,
                        &self.case.plan.payload(0, i),
                    )
                }),
                "frame lookup disagrees with generated transaction",
            )?;
            let next = self.status(&mut c, mode, inv)?;
            let delta = if frame {
                (1, selected, 0, 0)
            } else {
                (0, 0, 1, whole)
            };
            check_delta(&prior, &next, delta)?;
            prior = next;
        }
        let all = tier::Status::parse(c.tier()?)?;
        let read_bytes = if frame {
            inv.frame_bytes
        } else {
            inv.whole_bytes
        };
        ensure(
            all.object_reads == inv.transactions
                && all.object_read_bytes == read_bytes
                && all.through == inv.transactions
                && all.file_bytes == inv.object_bytes
                && all.moves == 0,
            "tier totals do not include the full per-point charge",
        )?;
        self.case.history(&mut c, self.id, 0, 0)?;
        let after = self.status(&mut c, mode, inv)?;
        let replay = after.whole_bytes.checked_sub(prior.whole_bytes);
        ensure(
            after.frame_reads == prior.frame_reads
                && after.frame_bytes == prior.frame_bytes
                && after.durable() == prior.durable()
                && replay.is_some_and(|n| n >= inv.object_bytes),
            "feed or audit bypassed whole verification",
        )?;
        self.case.stop(&mut server, &mut c)?;
        let file = root.join("store.qdb").metadata()?;
        Ok(Sample {
            repetition,
            mode,
            open_us,
            points: summarize("point", &times),
            read_bytes,
            proof_bytes: prior.proof_bytes,
            audit_and_replay_bytes: replay.expect("checked read delta"),
            catalog_bytes: file.len(),
            allocated_catalog_bytes: file.blocks() * 512,
        })
    }
}

fn check_delta(before: &Status, after: &Status, expected: (u64, u64, u64, u64)) -> Result<()> {
    let (f, fb, w, wb) = expected;
    ensure(
        after.durable() == before.durable()
            && after.built_ranges == 0
            && !after.pending
            && after.frame_reads.checked_sub(before.frame_reads) == Some(f)
            && after.frame_bytes.checked_sub(before.frame_bytes) == Some(fb)
            && after.whole_reads.checked_sub(before.whole_reads) == Some(w)
            && after.whole_bytes.checked_sub(before.whole_bytes) == Some(wb),
        "point read did not charge exactly its independently inventoried span",
    )
}

fn medians(samples: &[Sample], mode: &str) -> Value {
    let arms: Vec<_> = samples.iter().filter(|s| s.mode == mode).collect();
    let median = |metric: fn(&Sample) -> u64| {
        let mut values: Vec<_> = arms.iter().map(|s| metric(s)).collect();
        values.sort_unstable();
        (values[values.len() / 2] as f64 + values[(values.len() - 1) / 2] as f64) / 2.0
    };
    json!({"point_p50_us":median(|s|s.points.p50_us),"point_p95_us":median(|s|s.points.p95_us),
        "point_p99_us":median(|s|s.points.p99_us),"read_bytes":median(|s|s.read_bytes),
        "catalog_bytes":median(|s|s.catalog_bytes),"allocated_catalog_bytes":median(|s|s.allocated_catalog_bytes),
        "open_us":median(|s|s.open_us)})
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    let plan = Workload {
        seed: SEED,
        clients: 1,
        operations: number(cli, "operations", 128)?,
        payload_bytes: number(cli, "payload-bytes", 2048)?,
    };
    plan.validate()?;
    let policy = Partition {
        rows: number(cli, "partition-rows", 16)?,
        hot_rows: 0,
        interval_ms: 1,
    };
    let repetitions = number(cli, "repetitions", 3)?;
    ensure(
        plan.operations >= 16
            && (1..=plan.operations).contains(&policy.rows)
            && (1..=5).contains(&repetitions),
        "expected 16..=256 operations, 1..=operations partition rows and 1..=5 repetitions",
    )?;
    let external = cli.flags.get("tier-work");
    if let Some(path) = external {
        TierPlan::validate(required(cli, "work")?, path)?;
    }
    let case = Case::new(cli, plan, policy)?;
    let path = external.map_or_else(|| case.dir.join("objects"), PathBuf::from);
    let objects = fresh_work(&path)?;
    let mut samples = Vec::new();
    let mut setup = None;
    let result = (|| -> Result<()> {
        let (id, _) = case.seed()?;
        let study = Study {
            case: &case,
            id,
            objects: objects.clone(),
        };
        let evidence = setup.insert(study.setup()?);
        for i in 1..=repetitions {
            let mut order = ["whole", "frame"];
            if i % 2 == 0 {
                order.reverse();
            }
            for mode in order {
                samples.push(study.measure(i, mode, &evidence.inventory)?);
            }
        }
        ensure(
            inventory::inspect(&objects, id, plan.operations)? == evidence.inventory,
            "immutable object inventory changed during comparison",
        )
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let paired = result
        .is_ok()
        .then(|| json!({"whole":medians(&samples,"whole"),"frame":medians(&samples,"frame")}));
    let report = json!({"schema":"qoredb-goals/bench-frames/v1","status":status,"qualification":"none",
        "binary":case.bin.artifact(),"workload":plan.row(),"objects":objects,"partition":case.policy,
        "repetitions":repetitions,"setup":setup,"samples":samples,"medians":paired,
        "failure":result.as_ref().err().map(ToString::to_string)});
    let report_path = case.dir.join("report.json");
    fs::write(&report_path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        if let Some(s) = setup {
            println!(
                "{} positions · {} objects · {} proof bytes · {} backfill bytes in {} us",
                s.inventory.transactions,
                s.inventory.ranges,
                s.build.proof_bytes,
                s.build.backfill_bytes,
                s.build_us
            );
        }
        for s in samples {
            println!(
                "{} {} · {} point bytes · p95 {} us · {} catalog bytes",
                s.repetition, s.mode, s.read_bytes, s.points.p95_us, s.catalog_bytes
            );
        }
        if let Err(e) = &result {
            eprintln!("{e}");
        }
        println!(
            "{status} · generated local history · {}",
            report_path.display()
        );
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
