pub(super) use super::super::history::write;
use super::super::{Result, Run, history::History};
use crate::check_store::runner::support::path_string;
use std::path::Path;

pub(super) struct Fixture {
    pub history: History,
    pub store: [u8; 16],
    pub part: String,
    pub base: String,
    pub final_package: String,
    pub restored: String,
}

impl Fixture {
    pub(super) fn create(run: &mut Run<'_>) -> Result<Self> {
        let history = History::create(run, "partition", "qzpart")?;
        let dir = Path::new(&run.session.work);
        let f = Self {
            store: history.store,
            history,
            part: path_string(&dir.join("partition"))?,
            base: path_string(&dir.join("partition-base"))?,
            final_package: path_string(&dir.join("partition-final-package"))?,
            restored: path_string(&dir.join("partition-restored"))?,
        };
        f.history.copies(run, &[&f.base])?;
        Ok(f)
    }
}
