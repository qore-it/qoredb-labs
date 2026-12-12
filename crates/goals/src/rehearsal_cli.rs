use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::process::ExitCode;

use qoredb_goals::archive::Observation;
use qoredb_goals::canonical::{digest_of, is_sha256, sha256_hex};
use qoredb_goals::{Archive, FLOOR_LOGICAL_RETAINED_BYTES, GoalError, TaskKey, qoredb_gate};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;

use super::{Cli, print_json, required};

const MAX_RECORD_BYTES: u64 = 4 * 1024 * 1024;
const REQUIRED_CHECKS: &[&str] = &[
    "manifest_pinned",
    "manifest_unchanged",
    "chunk_hashes_verified",
    "source_unchanged",
    "canonical_feed_agrees",
    "restored_authority_identity",
    "verify_store_matches",
    "restore_report_matches",
    "guard_cursor_present",
    "guard_verify_reads_bytes",
    "deadline",
];

pub fn record(cli: &Cli) -> Result<ExitCode, GoalError> {
    let dir = Path::new(required(cli, "evidence-dir")?);
    let archive_path = required(cli, "archive")?;
    let observation = assess(dir)?;
    let mut archive = Archive::open_or_init(archive_path)?;
    let run = archive.record_observation(observation)?;
    let checked = run.observation.blockers.is_empty();
    if cli.json {
        print_json(&run)?;
    } else {
        let details = &run.observation.details;
        let status = if checked { "checked" } else { "blocked" };
        let action = details["next_action"].as_str().unwrap_or_default();
        println!("{}: rehearsal {status}; not multi-PB evidence", run.run_id);
        println!("  {action}");
        for blocker in &run.observation.blockers {
            println!("  - {blocker}");
        }
    }
    Ok(if checked {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    })
}

fn assess(dir: &Path) -> Result<Observation, GoalError> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(GoalError::Invalid(
            "--evidence-dir must be a non-symlink directory".into(),
        ));
    }
    let mut packet = Packet {
        dir,
        artifacts: BTreeMap::new(),
        blockers: Vec::new(),
    };
    let summary: Summary = packet.read("summary.json")?.ok_or_else(|| {
        GoalError::Invalid(format!(
            "no completed rehearsal summary ({})",
            packet.blockers.join(", ")
        ))
    })?;
    if summary.command != "import-rehearsal" {
        return Err(GoalError::Invalid("not an import-rehearsal summary".into()));
    }

    let source_class = summary.source_class();
    packet.require(source_class.is_some(), "inconsistent_source_declarations");
    packet.require(summary.verdict == "pass", "rehearsal_did_not_pass");
    packet.require(summary.checks_match(), "missing_or_failed_required_checks");
    if let Some(checks) = packet.read::<Vec<Check>>("checks.json")? {
        packet.require(checks == summary.checks, "mismatch:checks.json");
    }
    packet.require(summary.import_matches(), "import_counts_do_not_reconcile");
    packet.require(summary.feeds_match(), "canonical_feeds_do_not_match");
    packet.require(summary.backup_matches(), "backup_summary_does_not_match");
    for name in ["backup.json", "verify.json", "restore.json"] {
        if let Some(receipt) = packet.read::<PackageReceipt>(name)? {
            packet.require(
                receipt.sha256 == summary.backup.sha256
                    && receipt.physical_bytes == summary.backup.physical_bytes
                    && receipt.store == summary.store,
                &format!("mismatch:{name}"),
            );
        }
    }
    packet.require(
        summary.total_ms >= 0.0
            && summary.limits.deadline_sec > 0
            && summary.total_ms <= summary.limits.deadline_sec as f64 * 1000.0,
        "rehearsal_deadline_not_met",
    );
    let next_action = if !packet.blockers.is_empty() {
        "Resolve the listed evidence or rehearsal failures before sizing the next run."
    } else if source_class == Some("declared_approved") {
        "Have the owner review the slice and measured time and space before choosing the next scale."
    } else {
        "Use an approved representative slice next; do not scale from this fixture."
    };
    let gate = qoredb_gate();
    Ok(Observation {
        task: TaskKey::new("import-rehearsal", "evidence-admission"),
        artifacts_sha256: packet.artifacts,
        blockers: packet.blockers,
        details: json!({
            "kind": "bounded_import_rehearsal",
            "source_class": source_class,
            "qualification_evidence": false,
            "product_gate": gate.id(),
            "product_gate_sha256": digest_of(&gate)?,
            "product_floor_logical_bytes": FLOOR_LOGICAL_RETAINED_BYTES,
            "next_action": next_action,
            "reported": {
                "manifest_sha256": is_sha256(&summary.source.manifest_sha256)
                    .then_some(summary.source.manifest_sha256),
                "input_bytes": summary.source.total_input_bytes,
                "transactions": summary.store.head,
                "events": summary.store.events,
                "retained_logical_payload_bytes": summary.store.logical_payload_bytes,
                "checks_passed": summary.checks_passed,
                "checks_total": summary.checks_total,
                "elapsed_ms_rounded_up": summary.total_ms.ceil() as u64,
                "store_allocated_bytes": summary.sizes.store.allocated,
                "backup_payload_file_bytes": summary.backup.physical_bytes,
                "restore_allocated_bytes": summary.sizes.restore.allocated,
            },
        }),
    })
}

struct Packet<'a> {
    dir: &'a Path,
    artifacts: BTreeMap<String, String>,
    blockers: Vec<String>,
}

impl Packet<'_> {
    fn require(&mut self, ok: bool, blocker: &str) {
        if !ok {
            self.blockers.push(blocker.into());
        }
    }

    fn read<T: DeserializeOwned>(&mut self, name: &str) -> Result<Option<T>, GoalError> {
        let path = self.dir.join(name);
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.blockers.push(format!("missing:{name}"));
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        };
        if !metadata.is_file() || metadata.len() > MAX_RECORD_BYTES {
            self.blockers.push(format!("invalid:{name}"));
            return Ok(None);
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(MAX_RECORD_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_RECORD_BYTES {
            self.blockers.push(format!("invalid:{name}"));
            return Ok(None);
        }
        self.artifacts.insert(name.into(), sha256_hex(&bytes));
        match serde_json::from_slice(&bytes) {
            Ok(value) => Ok(Some(value)),
            Err(_) => {
                self.blockers.push(format!("invalid:{name}"));
                Ok(None)
            }
        }
    }
}

#[derive(Deserialize)]
struct Summary {
    command: String,
    verdict: String,
    profile: Profile,
    source: Source,
    limits: Limits,
    expected: Inventory,
    expected_logical_payload_bytes: u64,
    import: Import,
    store: Store,
    restore: Store,
    backup: Backup,
    canonical_feed_sha256: Feeds,
    sizes: Sizes,
    total_ms: f64,
    checks: Vec<Check>,
    checks_passed: usize,
    checks_total: usize,
}

impl Summary {
    fn source_class(&self) -> Option<&'static str> {
        if self.source.kind != self.profile.kind
            || self.source.synthetic_shape != self.profile.synthetic_only
            || !is_sha256(&self.source.manifest_sha256)
        {
            return None;
        }
        let pin = self.source.pinned_manifest_sha256.as_deref();
        let matches_pin = pin == Some(self.source.manifest_sha256.as_str());
        match (
            self.source.kind.as_str(),
            self.source.synthetic_shape,
            self.profile.authorization_kind.as_str(),
        ) {
            ("synthetic", true, "synthetic-only") if pin.is_none() => Some("synthetic"),
            ("approved", true, "synthetic-approved-shape") if matches_pin => {
                Some("synthetic_approved_shape")
            }
            ("approved", false, "approved") if matches_pin => Some("declared_approved"),
            _ => None,
        }
    }

    fn checks_match(&self) -> bool {
        self.checks_total == self.checks.len()
            && self.checks_passed == self.checks_total
            && self.checks.iter().all(|check| check.ok)
            && REQUIRED_CHECKS.iter().all(|name| {
                self.checks
                    .iter()
                    .filter(|check| check.name == *name)
                    .count()
                    == 1
            })
    }

    fn import_matches(&self) -> bool {
        self.import.limit > 0
            && self.import.start.committed == self.import.limit
            && self.import.start.verdict == "in_progress"
            && self.import.resume.committed > 0
            && self.import.resume.verdict == "complete"
            && self.import.resume.replayed == 0
            && self.import.limit.checked_add(self.import.resume.committed)
                == Some(self.expected.transactions)
            && self.store.head == self.expected.transactions
            && self.store.events == self.expected.events
            && self.store.logical_payload_bytes == self.expected_logical_payload_bytes
            && self.restore == self.store
    }

    fn feeds_match(&self) -> bool {
        let feeds = &self.canonical_feed_sha256;
        is_sha256(&feeds.expected)
            && feeds.expected == feeds.live
            && feeds.expected == feeds.restored
    }

    fn backup_matches(&self) -> bool {
        self.backup.physical_bytes > 0
            && is_sha256(&self.backup.sha256)
            && self.backup.sha256 == self.backup.verify_sha256
    }
}

#[derive(Deserialize)]
struct Profile {
    kind: String,
    synthetic_only: bool,
    authorization_kind: String,
}

#[derive(Deserialize)]
struct Source {
    kind: String,
    synthetic_shape: bool,
    total_input_bytes: u64,
    manifest_sha256: String,
    pinned_manifest_sha256: Option<String>,
}

#[derive(Deserialize)]
struct Limits {
    deadline_sec: u64,
}

#[derive(Deserialize)]
struct Inventory {
    transactions: u64,
    events: u64,
}

#[derive(Deserialize)]
struct Import {
    limit: u64,
    start: ImportStart,
    resume: ImportResume,
}

#[derive(Deserialize)]
struct ImportStart {
    committed: u64,
    verdict: String,
}

#[derive(Deserialize)]
struct ImportResume {
    committed: u64,
    replayed: u64,
    verdict: String,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Store {
    store_id: [u8; 16],
    head: u64,
    events: u64,
    logical_payload_bytes: u64,
}

#[derive(Deserialize)]
struct Backup {
    sha256: String,
    verify_sha256: String,
    physical_bytes: u64,
}

#[derive(Deserialize)]
struct PackageReceipt {
    sha256: String,
    physical_bytes: u64,
    store: Store,
}

#[derive(Deserialize)]
struct Feeds {
    expected: String,
    live: String,
    restored: String,
}

#[derive(Deserialize)]
struct Sizes {
    store: Allocation,
    restore: Allocation,
}

#[derive(Deserialize)]
struct Allocation {
    allocated: u64,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Check {
    name: String,
    ok: bool,
}
