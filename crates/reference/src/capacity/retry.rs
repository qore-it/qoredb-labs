use super::{lifecycle::Seeds, meter::Run};
use crate::{
    Result, run,
    script::{self, History},
};
use qoredb::quorum::{Head, Mode, Transaction};
use qoredb_reference::{backup, checked, local::Local};
use std::{fs, path::Path};

#[derive(Default)]
pub(super) struct Replay {
    heads: Vec<Head>,
    inputs: Vec<Vec<Transaction>>,
    count: usize,
}

impl Replay {
    pub fn count(&self) -> usize {
        self.count
    }

    // Only a live authority can build the opaque client transactions.
    pub fn prepare(
        &mut self,
        root: &Path,
        seeds: &Seeds,
        scratch: &Path,
        run: &Run,
        h: &History,
    ) -> Result<()> {
        let groups = run.case.warm + run.case.groups;
        if self.inputs.len() < groups as usize {
            let seed = &seeds.shallow;
            let db = scratch.join("replay");
            backup::restore(&root.join("start-0"), seed, &db)?;
            let mut local = Local::open(&db, seed.config, 8)?;
            let mut model = History::prefix(seed.config.domain, &h.log[..24], groups)?;
            let mut heads = vec![seed.head.clone()];
            let mut inputs = vec![];
            for i in 0..groups {
                let (tx, commands) = script::prepare(local.service(), &model.oracle, 25 + i * 4)?;
                let batch = checked(local.service_mut().certify(Mode::Ordered, &tx))?;
                model.accept_group(commands, &batch)?;
                heads.push(local.head().clone());
                inputs.push(tx);
            }
            if !h.log.starts_with(&model.log) || !heads.starts_with(&self.heads) {
                return Err("different ordered replay".into());
            }
            drop(local);
            fs::remove_dir_all(db).map_err(|e| e.to_string())?;
            self.heads = heads;
            self.inputs = inputs;
        }
        for window in &run.transfers {
            let cut = &window.window.through;
            if cut.slot >= 24 && self.heads.get(((cut.slot - 24) / 4) as usize) != Some(cut) {
                return Err("learner copied a different history".into());
            }
        }
        Ok(())
    }

    pub fn check(&mut self, local: &mut Local, h: &History, run: &Run) -> Result<usize> {
        let from = run.case.warm as usize;
        let end = from + run.case.groups as usize;
        let checked = run::retries(local, h, &self.inputs[from..end])?;
        if checked != 4 * (end - from) {
            return Err("missing certified retries".into());
        }
        self.count += checked;
        Ok(checked)
    }
}
