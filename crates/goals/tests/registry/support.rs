use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub use qoredb_goals::registry::{
    inspect as api_inspect, lookup as api_lookup, record as api_record, register as api_register,
};
use qoredb_goals::{
    AssessmentOutcome, GoalError,
    canonical::sha256_hex,
    registry::{Action, EMPTY, Event, Proposal, Snapshot, Source},
};
use tempfile::TempDir;

pub const INSTALLATION: &str = "prod-node-1";

pub fn pin(tag: &str) -> String {
    sha256_hex(tag.as_bytes())
}

pub fn content(tag: &str) -> Vec<u8> {
    tag.as_bytes().to_vec()
}

pub fn rev(ch: char) -> String {
    ch.to_string().repeat(40)
}

pub fn source(tag: &str, revision: &str) -> Source {
    Source {
        revision: revision.into(),
        version: "1.2.3".into(),
        tree_sha256: pin(&format!("{tag}:tree")),
        lock_sha256: pin(&format!("{tag}:lock")),
        manifest_sha256: pin(&format!("{tag}:manifest")),
        verification_sha256: pin(&format!("{tag}:verification")),
        files: 42,
    }
}

pub fn proposal(name: &str, revision: &str, tag: &str) -> Proposal {
    Proposal {
        name: name.into(),
        source: source(tag, revision),
    }
}

pub fn built(production_revision: &str, binary_tag: &str) -> Action {
    Action::Built {
        production_revision: production_revision.into(),
        binary_sha256: pin(binary_tag),
    }
}

pub fn reviewed(outcome: AssessmentOutcome) -> Action {
    Action::Reviewed { outcome }
}

pub fn event_for(
    installation: &str,
    release: &str,
    source_sha256: &str,
    at_unix_seconds: u64,
    evidence_tag: &str,
    action: Action,
) -> Event {
    Event {
        schema: "qoredb/production-event/v1".into(),
        installation: installation.into(),
        release: release.into(),
        source_sha256: source_sha256.into(),
        at_unix_seconds,
        evidence_sha256: pin(evidence_tag),
        action,
    }
}

pub fn event(
    release: &str,
    source_sha256: &str,
    at_unix_seconds: u64,
    evidence_tag: &str,
    action: Action,
) -> Event {
    event_for(
        INSTALLATION,
        release,
        source_sha256,
        at_unix_seconds,
        evidence_tag,
        action,
    )
}

pub struct Fixture {
    pub root: TempDir,
    pub registry: PathBuf,
    pub history: PathBuf,
    pub source_head: String,
    pub history_head: String,
}

impl Fixture {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let registry = root.path().join("labs-registry");
        let history = root.path().join("production-history");
        Self {
            root,
            registry,
            history,
            source_head: EMPTY.into(),
            history_head: EMPTY.into(),
        }
    }

    pub fn register(&mut self, proposal: Proposal) -> String {
        let pin = api_register(&self.registry, &self.source_head, proposal).unwrap();
        self.source_head = pin.clone();
        pin
    }

    pub fn register_source(&mut self, name: &str, revision: &str, tag: &str) -> String {
        self.register(proposal(name, revision, tag))
    }

    pub fn record_ok(&mut self, event: Event) -> String {
        let head = api_record(&self.registry, &self.history, &self.history_head, event)
            .unwrap_or_else(|error| panic!("record failed: {error}"));
        self.history_head = head.clone();
        head
    }

    pub fn try_record(&self, event: Event) -> Result<String, GoalError> {
        api_record(&self.registry, &self.history, &self.history_head, event)
    }

    pub fn inspect(&self) -> Snapshot {
        api_inspect(&self.registry, Some(&self.history), None, None).unwrap()
    }

    pub fn inspect_filtered(
        &self,
        since: Option<&str>,
        since_event: Option<&str>,
    ) -> Result<Snapshot, GoalError> {
        api_inspect(&self.registry, Some(&self.history), since, since_event)
    }

    pub fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.root.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    pub fn event_file(&self, name: &str, event: &Event) -> (PathBuf, String) {
        let raw = serde_json::to_vec_pretty(event).unwrap();
        let path = self.write(name, &raw);
        (path, sha256_hex(&raw))
    }

    pub fn evidence_file(&self, name: &str, evidence_tag: &str) -> PathBuf {
        self.write(name, &content(evidence_tag))
    }
}

pub fn build_release(
    fixture: &mut Fixture,
    release: &str,
    source_sha256: &str,
    production_revision: &str,
    at: &mut u64,
    prefix: &str,
) {
    let build = event(
        release,
        source_sha256,
        *at,
        &format!("{prefix}-build"),
        built(production_revision, &format!("{prefix}-binary")),
    );
    fixture.record_ok(build);
    *at += 10;
}

pub fn review_approve_deploy(
    fixture: &mut Fixture,
    release: &str,
    source_sha256: &str,
    at: &mut u64,
    prefix: &str,
) {
    fixture.record_ok(event(
        release,
        source_sha256,
        *at,
        &format!("{prefix}-review"),
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    *at += 10;
    fixture.record_ok(event(
        release,
        source_sha256,
        *at,
        &format!("{prefix}-approval"),
        Action::Approved,
    ));
    *at += 10;
    fixture.record_ok(event(
        release,
        source_sha256,
        *at,
        &format!("{prefix}-deploy"),
        Action::Deployed,
    ));
    *at += 10;
}

pub fn failure<T>(result: Result<T, GoalError>) -> GoalError {
    match result {
        Ok(_) => panic!("operation unexpectedly succeeded"),
        Err(error) => error,
    }
}

pub fn entry_names(path: &Path) -> Vec<String> {
    if !path.exists() {
        return Vec::new();
    }
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

pub fn write_ledger(path: &Path, entries: &[Vec<u8>]) {
    fs::create_dir(path).unwrap();
    for (index, bytes) in entries.iter().enumerate() {
        fs::write(path.join(format!("{:08}.json", index + 1)), bytes).unwrap();
    }
}

pub fn command(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(args)
        .output()
        .expect("run qoredb-goals")
}
