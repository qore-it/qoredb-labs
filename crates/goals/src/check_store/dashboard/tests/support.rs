use super::*;

pub(super) fn coded(report: &mut Value, version: u8, passed: impl Fn(&str) -> bool) {
    if version >= 20 && passed("placement.audit") {
        report["placement"] = json!(crate::check_store::placement::fixture());
    }
    if version >= 21 && passed("window.audit") {
        report["window"] = json!(crate::check_store::window::fixture());
    }
    if version >= 22 && passed("scrub.audit") {
        report["scrub"] = json!(crate::check_store::scrub::fixture());
    }
    if version >= 23 && passed("extent.audit") {
        report["extent"] = json!(crate::check_store::extent::fixture());
    }
    if version >= 24 && passed("reflink.audit") {
        use crate::check_store::reflink::{Capability, fixture};
        report["reflink"] = json!(fixture(Capability::Clone));
    }
}

pub(super) fn projection(history: &History) -> Value {
    serde_json::to_value(super::super::view::build(&history.entries)).unwrap()
}

pub(super) fn entry_path(dir: &Path, sequence: u64) -> PathBuf {
    std::fs::read_dir(dir.join("entries"))
        .unwrap()
        .map(|r| r.unwrap())
        .find(|f| {
            f.file_name()
                .to_string_lossy()
                .starts_with(&format!("{sequence:06}-"))
        })
        .unwrap()
        .path()
}

pub(super) fn load(dir: &Path) -> Result<History, qoredb_goals::GoalError> {
    History::open(dir, true)
}

pub(super) fn ids(version: u8) -> Vec<&'static str> {
    crate::check_store::progress::inventory(&format!("qoredb-goals/check-store-report/v{version}"))
        .unwrap()
}

pub(super) fn digest(seed: u8) -> String {
    format!("{:02x}", seed).repeat(32)
}
