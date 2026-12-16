use super::*;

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
