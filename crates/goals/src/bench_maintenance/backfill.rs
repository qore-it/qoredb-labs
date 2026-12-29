//! Fixed arrivals on three restorations of one partially indexed history.
use crate::{
    Cli,
    bench_server::{
        matched::{Result, ensure, micros},
        number,
        process::{self, Binary, Service, ServiceOptions, SocketDir},
        protocol::{Connection, Maintenance, StoreId, StoreInfo},
    },
    check_store::process::sha256_file,
    required,
};
use qoredb_goals::{GoalError, canonical::sha256_hex};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{BufWriter, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

mod load;
mod metrics;
mod model;
mod reads;
mod replay;
pub(crate) use replay::verify;

pub(crate) const FLAGS: &[&str] = &["bin", "bin-sha256", "work", "rate", "seconds", "order"];
const SEED: u64 = model::SEED_SLOTS;
const PREFIX_INDEX: u64 = 16;
const CACHE: usize = 512 << 20;
const LIMIT: Duration = Duration::from_secs(1800);
const PROTOCOL: &[u8] = include_bytes!("../../../../docs/research/backfill-protocol.md");

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Default,
    Fast,
    Covered,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Fast => "fast",
            Self::Covered => "covered",
        }
    }
    fn policy(self) -> Maintenance {
        let (rows, interval_ms) = if self == Self::Fast { (16, 1) } else { (8, 25) };
        Maintenance {
            mode: "auto".into(),
            rows,
            interval_ms,
        }
    }
}

#[derive(Clone, Copy, Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    rate: u64,
    seconds: u64,
    arms: [Arm; 3],
}

impl Plan {
    fn parse(cli: &Cli) -> Result<Self> {
        let rate = number(cli, "rate", 0)? as u64;
        let seconds = number(cli, "seconds", 24)? as u64;
        ensure(
            matches!(rate, 600 | 1200) && (2..=32).contains(&seconds),
            "backfill requires --rate 600 or 1200 and 2..=32 seconds",
        )?;
        let mut arms = [Arm::Default, Arm::Fast, Arm::Covered];
        match cli
            .flags
            .get("order")
            .map(String::as_str)
            .unwrap_or("forward")
        {
            "forward" => (),
            "reverse" => arms.reverse(),
            _ => {
                return Err(GoalError::Invalid(
                    "expected forward or reverse order".into(),
                ));
            }
        }
        Ok(Self {
            rate,
            seconds,
            arms,
        })
    }
    fn count(self) -> u64 {
        self.rate * self.seconds
    }
    fn horizon(self) -> u64 {
        self.seconds * 1_000_000
    }
}

fn fresh(path: &Path) -> Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| GoalError::Invalid("missing work parent".into()))?;
    let meta = parent.symlink_metadata()?;
    ensure(
        parent.is_absolute()
            && parent.canonicalize()? == parent
            && meta.is_dir()
            && meta.mode() & 0o7777 == 0o700
            && meta.uid() == fs::metadata("/proc/self")?.uid(),
        "use an absolute work path under an owned, private 0700 directory",
    )?;
    ensure(
        !path.starts_with(std::env::current_dir()?),
        "keep generated work outside the checkout",
    )?;
    fs::DirBuilder::new().mode(0o700).create(path)?;
    Ok(path.to_owned())
}

fn save(path: &Path, value: &impl Serialize) -> Result<String> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    let mut file = File::create_new(path)?;
    file.write_all(&bytes)?;
    file.sync_all()?;
    File::open(path.parent().expect("report directory"))?.sync_all()?;
    Ok(sha256_hex(&bytes))
}

struct Trial {
    bin: Binary,
    dir: PathBuf,
    sockets: SocketDir,
    deadline: Instant,
    plan: Plan,
}

impl Trial {
    fn cli(&self, op: &str, paths: &[&Path]) -> Result<Value> {
        self.bin.verify()?;
        let mut args = vec![op.into()];
        args.extend(paths.iter().map(|p| p.as_os_str().to_owned()));
        let budget = self.deadline.saturating_duration_since(Instant::now());
        ensure(!budget.is_zero(), "backfill trial deadline")?;
        Ok(process::run_json(self.bin.path(), &args, budget.min(Duration::from_secs(180)))?.0)
    }

    fn audit(&self, root: &Path, id: StoreId, order: &[u64]) -> Result<Value> {
        let expected = model::feed_digest(id, order)?;
        let observed = self.cli("release-audit", &[root])?;
        let n = order.len() as u64;
        ensure(
            observed["schema"] == "qoredb/release-audit/v1"
                && observed["scope"] == "main"
                && observed["binary_sha256"] == self.bin.artifact().sha256
                && observed["store_id"] == json!(id)
                && observed["head"] == n
                && observed["events"] == 2 * n
                && observed["logical_payload_bytes"] == n * 50_000
                && observed["feed_sha256"] == expected
                && observed["audit_pages"] == observed["feed_pages"]
                && observed["feed_pages"]
                    .as_u64()
                    .is_some_and(|p| p >= n.div_ceil(64)),
            "closed history differs from generated inputs or durable order",
        )?;
        Ok(observed)
    }

    fn seed(&self) -> Result<(StoreId, Value)> {
        let root = self.dir.join("source");
        let input = self.dir.join("prefix.ndjson");
        let mut out = BufWriter::new(File::create_new(&input)?);
        for slot in 0..SEED {
            serde_json::to_writer(&mut out, &model::request(slot))?;
            out.write_all(b"\n")?;
        }
        out.flush()?;
        out.get_ref().sync_all()?;
        drop(out);
        let info: StoreInfo = serde_json::from_value(self.cli("init", &[&root])?["info"].clone())?;
        let ingest = self.cli("ingest", &[&root, &input])?;
        ensure(
            info.head == 0
                && ingest["store_consistent"] == true
                && ingest["failed"] == 0
                && ingest["committed"] == SEED,
            "prefix ingestion failed",
        )?;
        let start_index = self.cli("index", &[&root, Path::new("--limit"), Path::new("16")])?;
        ensure(
            start_index["head"] == SEED
                && start_index["through"] == PREFIX_INDEX
                && start_index["complete"] == false,
            "seed must have partial text coverage",
        )?;
        let audit = self.audit(&root, info.store_id, &(0..SEED).collect::<Vec<_>>())?;
        let backup = self.dir.join("package");
        let package = self.cli("backup", &[&root, &backup])?;
        ensure(
            self.cli("verify", &[&backup])? == package,
            "prefix snapshot mismatch",
        )?;
        save(
            &self.dir.join("seed.json"),
            &json!({"audit":audit,"snapshot":package,"text":start_index}),
        )?;
        Ok((info.store_id, package))
    }

    fn launch(&self, arm: Arm, root: &Path) -> Result<Service> {
        self.bin.verify()?;
        Service::start_local_cached(
            self.bin.path(),
            root,
            &self.sockets.socket(arm.name())?,
            ServiceOptions {
                max_clients: 16,
                serial: false,
                group_size: 8,
                maintenance: Some(arm.policy()),
                partition: None,
                tier: None,
                tier_read: None,
                tier_cache_bytes: None,
            },
            CACHE,
            &self.dir.join(format!("{}.log", arm.name())),
            self.deadline,
        )
    }

    fn measure(&self, arm: Arm, id: StoreId, package: &Value) -> Result<Value> {
        let root = self.dir.join(arm.name());
        let restored = self.cli("restore", &[&self.dir.join("package"), &root])?;
        let file = root.join("store.qdb");
        let (digest, bytes) = sha256_file(&file)?;
        ensure(
            restored == *package
                && restored["sha256"] == digest
                && restored["physical_bytes"] == bytes,
            "arm differs from the shared snapshot",
        )?;
        let prebuild_us = if arm == Arm::Covered {
            let t = Instant::now();
            let state = self.cli("index", &[&root])?;
            ensure(
                state["through"] == SEED && state["complete"] == true,
                "offline coverage failed",
            )?;
            micros(t)
        } else {
            0
        };
        let mut server = self.launch(arm, &root)?;
        ensure(server.ready().store_id == id, "wrong service store")?;
        let result = load::run(self, &server, arm, id);
        let mut stopper = Connection::connect(server.socket(), self.deadline)?;
        ensure(
            stopper.info()?.store_id == id && stopper.shutdown()?,
            "shutdown unconfirmed",
        )?;
        let left = self.deadline.saturating_duration_since(Instant::now());
        ensure(
            server
                .await_exit(left.min(Duration::from_secs(60)))?
                .is_some_and(|s| s.success())
                && !server.socket().exists(),
            "service did not close cleanly",
        )?;
        let (mut report, order) = result?;
        report["audit"] = self.audit(&root, id, &order)?;
        report["arm"] = json!(arm);
        report["offline_prebuild_us"] = json!(prebuild_us);
        report["readiness_us"] = json!(server.readiness().as_micros());
        report["file_bytes"] = json!(file.metadata()?.len());
        save(&self.dir.join(format!("{}.json", arm.name())), &report)?;
        Ok(report)
    }

    fn compare(&self) -> Result<Value> {
        let reserve = 32u64 << 30;
        let bound = reserve + 18 * (SEED + self.plan.count()) * 50_000;
        ensure(
            metrics::available(&self.dir)? > bound,
            "insufficient comparison space",
        )?;
        let runner = sha256_file(&std::env::current_exe()?)?.0;
        let plan = json!({"schema":"qoredb-goals/backfill-plan/v1","plan":self.plan,
            "protocol_sha256":sha256_hex(PROTOCOL),"binary_sha256":self.bin.artifact().sha256,
            "runner_sha256":runner,"seed":SEED,"indexed":PREFIX_INDEX,"cache_bytes":CACHE,
            "writers":8,"readers":2,"deadline_seconds":LIMIT.as_secs(),"synthetic":true});
        let pin = save(&self.dir.join("plan.json"), &plan)?;
        let (id, package) = self.seed()?;
        let mut arms = vec![];
        for arm in self.plan.arms {
            ensure(
                metrics::available(&self.dir)? > reserve + 4 * (SEED + self.plan.count()) * 50_000,
                "not enough free space before restore",
            )?;
            arms.push(self.measure(arm, id, &package)?);
        }
        self.bin.verify()?;
        Ok(
            json!({"schema":"qoredb-goals/backfill/v1","plan":plan,"plan_sha256":pin,
            "snapshot_sha256":package["sha256"],"arms":arms,"synthetic":true,
            "qualification_evidence":false,"promotion":false,"deployment_authorized":false}),
        )
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let plan = Plan::parse(cli)?;
    let bin = Binary::trust(required(cli, "bin")?)?;
    ensure(
        bin.artifact().sha256 == required(cli, "bin-sha256")?,
        "expected executable pin",
    )?;
    let dir = fresh(Path::new(required(cli, "work")?))?;
    let sockets = SocketDir::create(&dir)?;
    sockets.socket("covered")?;
    let trial = Trial {
        bin,
        dir,
        sockets,
        plan,
        deadline: Instant::now() + LIMIT,
    };
    let result = match trial.compare() {
        Ok(result) => result,
        Err(e) => {
            save(
                &trial.dir.join("failure.json"),
                &json!({"error":e.to_string(),"qualification_evidence":false}),
            )?;
            return Err(e);
        }
    };
    let digest = save(&trial.dir.join("report.json"), &result)?;
    if cli.json {
        println!("{result}");
    } else {
        println!("Completed generated backfill comparison; report.json SHA-256 {digest}");
    }
    Ok(ExitCode::SUCCESS)
}
