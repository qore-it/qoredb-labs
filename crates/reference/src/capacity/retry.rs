use super::{Arm, lifecycle::Seeds, meter::Run};
use crate::{
    Result, run,
    script::{self, History},
};
use qoredb::quorum::{Head, Mode, Preparation, Transaction};
use qoredb_reference::{backup, checked, local::Local};
use std::{fs, path::Path};

#[derive(Default)]
pub(super) struct Replay {
    heads: Vec<Head>,
    inputs: Vec<Vec<Transaction>>,
    bindings: Vec<[String; 2]>,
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
        let width = run.case.width();
        if self.inputs.len() < (groups * width / 4) as usize {
            let seed = &seeds.shallow;
            let db = scratch.join("replay");
            backup::restore(&root.join("start-0"), seed, &db)?;
            let mut local = Local::open(&db, seed.config, 8)?;
            let mut model = History::scheduled(seed.config.domain, &h.log[..24], groups, width)?;
            let mut heads = vec![seed.head.clone()];
            let mut inputs = vec![];
            let mut bindings = vec![];
            for i in 0..groups {
                let (tx, commands) =
                    script::window(local.service(), &model.oracle, 25 + i * width, width)?;
                if width == 8 {
                    let prepare = |mode| {
                        checked(local.service().prepare_ordered(mode, &tx))
                            .map(|p| p.identity().to_owned())
                    };
                    bindings.push([prepare(Preparation::Log)?, prepare(Preparation::Span)?]);
                }
                for (part, chunk) in tx.chunks(4).zip(commands.chunks(4)) {
                    let batch = checked(local.service_mut().certify(Mode::Ordered, part))?;
                    model.accept_group(chunk.to_vec(), &batch)?;
                    heads.push(local.head().clone());
                    inputs.push(part.to_vec());
                }
            }
            if !h.log.starts_with(&model.log)
                || !heads.starts_with(&self.heads)
                || !bindings.starts_with(&self.bindings)
            {
                return Err("different ordered replay".into());
            }
            drop(local);
            fs::remove_dir_all(db).map_err(|e| e.to_string())?;
            self.heads = heads;
            self.inputs = inputs;
            self.bindings = bindings;
        }
        if matches!(run.case.arm, Arm::Log | Arm::Span) {
            let mode = usize::from(run.case.arm == Arm::Span);
            for (index, o) in run.offers.iter().enumerate() {
                if o.pair.as_ref().and_then(|p| p.identity.as_ref())
                    != Some(&self.bindings[index][mode])
                {
                    return Err("different prepared identity".into());
                }
            }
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
        let end = from + (run.case.groups * run.case.width() / 4) as usize;
        let checked = run::retries(local, h, &self.inputs[from..end])?;
        if checked != 4 * (end - from) {
            return Err("missing certified retries".into());
        }
        self.count += checked;
        Ok(checked)
    }
}
