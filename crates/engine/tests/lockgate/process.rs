use super::selection::{select_local, verify_binding};
use super::wire::{
    Binding, Costs, POINTER_SCHEMA, SELECTOR_SCHEMA, load_binding, lock_file, pointer_path,
    selector_path, state_file, sync_dir, writer_lock_path,
};
use serde::{Deserialize, Serialize};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};

pub const CHILD_ENV: &str = "QOREDB_LOCKGATE_CHILD";
pub const CHILD_MARKER: &str = "LOCKGATE_CHILD ";
pub const REPLY_MARKER: &str = "LOCKGATE_REPLY ";
pub const STOPS: [&str; 11] = [
    "before",
    "pointer_write",
    "pointer_sync",
    "pointer_rename",
    "pointer_dir",
    "selection_write",
    "selection_sync",
    "selection_rename",
    "selection_dir",
    "before_reply",
    "after_reply",
];

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum ChildSpec {
    Publish {
        root: PathBuf,
        binding: Binding,
        stop: Option<String>,
    },
    HoldWriter {
        root: PathBuf,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ChildReport {
    pub stage: String,
    pub replied: bool,
    pub reply: Option<Binding>,
    pub busy: bool,
    pub refusal: Option<String>,
    pub costs: Costs,
}

impl ChildReport {
    fn emit(&self) {
        let mut out = std::io::stdout().lock();
        writeln!(
            out,
            "{CHILD_MARKER}{}",
            serde_json::to_string(self).unwrap()
        )
        .unwrap();
        out.flush().unwrap();
    }
}

fn write_phase(tmp: &Path, bytes: &[u8], costs: &mut Costs) -> Result<(), &'static str> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(tmp)
        .map_err(|_| "io")?;
    file.write_all(bytes).map_err(|_| "io")?;
    costs.publication_bytes += bytes.len() as u64;
    Ok(())
}

fn publish_child(root: &Path, binding: &Binding, stop: Option<&str>) -> ChildReport {
    let mut report = ChildReport {
        stage: "publish".into(),
        ..Default::default()
    };
    if stop == Some("before") {
        return report;
    }
    let lock = match lock_file(&writer_lock_path(root), true) {
        Ok(file) => {
            report.costs.locks += 1;
            file
        }
        Err(refusal) => {
            report.busy = true;
            report.refusal = Some(refusal.to_string());
            return report;
        }
    };
    let checked = select_local(root, &mut report.costs).and_then(|prior| {
        if prior.store_id != binding.store_id
            || prior.cut != binding.cut
            || prior.generation.checked_add(1) != Some(binding.generation)
        {
            return Err("wrong-successor");
        }
        verify_binding(root, binding, &mut report.costs)
    });
    if let Err(reason) = checked {
        report.refusal = Some(reason.into());
        return finish(report, lock);
    }
    let local = root.join("local");
    let selector = root.join("selector");
    if fs::create_dir_all(&local).is_err() || fs::create_dir_all(&selector).is_err() {
        report.refusal = Some("io".into());
        return report;
    }
    let pointer_bytes = serde_json::to_vec(&state_file(binding, POINTER_SCHEMA)).unwrap();
    let selection_bytes = serde_json::to_vec(&state_file(binding, SELECTOR_SCHEMA)).unwrap();
    let pointer_tmp = local.join(".pointer.tmp");
    let pointer_target = pointer_path(root);
    let selection_tmp = selector.join(".selection.tmp");
    let selection_target = selector_path(root);
    if write_phase(&pointer_tmp, &pointer_bytes, &mut report.costs).is_err() {
        report.refusal = Some("io".into());
        return report;
    }
    if stop == Some("pointer_write") {
        return finish(report, lock);
    }
    report.costs.file_syncs += 1;
    {
        let file = OpenOptions::new().write(true).open(&pointer_tmp).unwrap();
        file.sync_all().unwrap();
    }
    if stop == Some("pointer_sync") {
        return finish(report, lock);
    }
    if let Err(error) = fs::rename(&pointer_tmp, &pointer_target) {
        report.refusal = Some(format!("io: {}", error.kind()));
        return finish(report, lock);
    }
    if stop == Some("pointer_rename") {
        return finish(report, lock);
    }
    sync_dir(&local);
    report.costs.dir_syncs += 1;
    assert_eq!(fs::read(&pointer_target).unwrap(), pointer_bytes);
    report.costs.readback_bytes += pointer_bytes.len() as u64;
    if stop == Some("pointer_dir") {
        return finish(report, lock);
    }
    if write_phase(&selection_tmp, &selection_bytes, &mut report.costs).is_err() {
        report.refusal = Some("io".into());
        return finish(report, lock);
    }
    if stop == Some("selection_write") {
        return finish(report, lock);
    }
    report.costs.file_syncs += 1;
    {
        let file = OpenOptions::new().write(true).open(&selection_tmp).unwrap();
        file.sync_all().unwrap();
    }
    if stop == Some("selection_sync") {
        return finish(report, lock);
    }
    if let Err(error) = fs::rename(&selection_tmp, &selection_target) {
        report.refusal = Some(format!("io: {}", error.kind()));
        return finish(report, lock);
    }
    if stop == Some("selection_rename") {
        return finish(report, lock);
    }
    sync_dir(&selector);
    report.costs.dir_syncs += 1;
    if stop == Some("selection_dir") {
        return finish(report, lock);
    }
    let written = fs::read(&selection_target).unwrap();
    assert_eq!(written, selection_bytes);
    report.costs.readback_bytes += selection_bytes.len() as u64;
    assert_eq!(
        load_binding(&selection_target, SELECTOR_SCHEMA).unwrap(),
        *binding
    );
    if stop == Some("before_reply") {
        return finish(report, lock);
    }
    {
        let mut out = std::io::stdout().lock();
        writeln!(
            out,
            "{REPLY_MARKER}{}",
            serde_json::to_string(binding).unwrap()
        )
        .unwrap();
        out.flush().unwrap();
    }
    report.replied = true;
    report.reply = Some(binding.clone());
    finish(report, lock)
}

fn finish(report: ChildReport, lock: File) -> ChildReport {
    drop(lock);
    report
}

fn hold_child(root: &Path) -> ! {
    let mut costs = Costs::default();
    let lock = match lock_file(&writer_lock_path(root), true) {
        Ok(file) => {
            costs.locks += 1;
            file
        }
        Err(refusal) => {
            ChildReport {
                stage: "hold".into(),
                busy: true,
                refusal: Some(refusal.to_string()),
                costs,
                ..Default::default()
            }
            .emit();
            std::process::exit(0);
        }
    };
    ChildReport {
        stage: "locked".into(),
        costs,
        ..Default::default()
    }
    .emit();
    let mut byte = [0u8; 1];
    let mut stdin = std::io::stdin().lock();
    if stdin.read_exact(&mut byte).is_err() {
        std::process::exit(2);
    }
    drop(lock);
    ChildReport {
        stage: "released".into(),
        costs,
        ..Default::default()
    }
    .emit();
    std::process::exit(0);
}

pub fn child_main(spec_text: &str) -> ! {
    let spec: ChildSpec = serde_json::from_str(spec_text).unwrap();
    let (ChildSpec::Publish { root, .. } | ChildSpec::HoldWriter { root }) = &spec;
    let parent = root.parent().unwrap();
    assert!(
        parent
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("qoredb-lockgate-")
    );
    assert_eq!(root.canonicalize().unwrap(), *root);
    assert!(root.join("packages").is_dir() && root.join("leases").is_dir());
    match spec {
        ChildSpec::Publish {
            root,
            binding,
            stop,
        } => {
            let report = publish_child(&root, &binding, stop.as_deref());
            report.emit();
        }
        ChildSpec::HoldWriter { root } => hold_child(&root),
    }
    std::process::exit(0);
}

#[derive(Debug)]
pub struct ChildOutput {
    pub success: bool,
    pub reports: Vec<ChildReport>,
    pub replies: Vec<Binding>,
    pub stderr: String,
}

impl ChildOutput {
    pub fn final_report(&self) -> &ChildReport {
        self.reports.last().expect("child report")
    }
}

fn parse_markers(stdout: &str) -> (Vec<ChildReport>, Vec<Binding>) {
    let mut reports = Vec::new();
    let mut replies = Vec::new();
    for line in stdout.lines() {
        if let Some(index) = line.find(CHILD_MARKER) {
            let rest = &line[index + CHILD_MARKER.len()..];
            if let Ok(report) = serde_json::from_str::<ChildReport>(rest.trim()) {
                reports.push(report);
            }
        }
        if let Some(index) = line.find(REPLY_MARKER) {
            let rest = &line[index + REPLY_MARKER.len()..];
            if let Ok(binding) = serde_json::from_str::<Binding>(rest.trim()) {
                replies.push(binding);
            }
        }
    }
    (reports, replies)
}

fn command(spec: &ChildSpec) -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command
        .args([
            "--ignored",
            "--exact",
            "publisher_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, serde_json::to_string(spec).unwrap());
    command
}

pub fn spawn_publish(root: &Path, binding: &Binding, stop: Option<&str>) -> ChildOutput {
    let spec = ChildSpec::Publish {
        root: root.to_path_buf(),
        binding: binding.clone(),
        stop: stop.map(str::to_string),
    };
    let output = command(&spec).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let (reports, replies) = parse_markers(&stdout);
    ChildOutput {
        success: output.status.success(),
        reports,
        replies,
        stderr,
    }
}

pub struct HolderProcess {
    child: Child,
    stdin: ChildStdin,
    reader: BufReader<ChildStdout>,
    stderr: ChildStderr,
    pub locked: ChildReport,
}

fn read_marker(reader: &mut BufReader<ChildStdout>) -> Option<ChildReport> {
    loop {
        let mut line = String::new();
        let read = reader.read_line(&mut line).ok()?;
        if read == 0 {
            return None;
        }
        if let Some(index) = line.find(CHILD_MARKER) {
            let rest = &line[index + CHILD_MARKER.len()..];
            if let Ok(report) = serde_json::from_str::<ChildReport>(rest.trim()) {
                return Some(report);
            }
        }
    }
}

pub fn spawn_holder(root: &Path) -> HolderProcess {
    let spec = ChildSpec::HoldWriter {
        root: root.to_path_buf(),
    };
    let mut child = command(&spec)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let locked = read_marker(&mut reader).expect("holder acquired marker");
    assert!(!locked.busy, "holder refused: {:?}", locked.refusal);
    assert_eq!(locked.stage, "locked");
    HolderProcess {
        child,
        stdin,
        reader,
        stderr,
        locked,
    }
}

impl HolderProcess {
    pub fn release(mut self) -> ChildReport {
        self.stdin.write_all(b"go\n").unwrap();
        self.stdin.flush().unwrap();
        drop(self.stdin);
        let released = read_marker(&mut self.reader).expect("holder release marker");
        assert_eq!(released.stage, "released");
        let status = self.child.wait().unwrap();
        let mut stderr = String::new();
        let _ = self.stderr.read_to_string(&mut stderr);
        assert!(status.success(), "holder failed: {status} {stderr}");
        released
    }
}
