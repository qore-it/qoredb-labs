use super::*;

impl Study<'_> {
    pub(super) fn call(
        &self,
        db: &Path,
        op: &str,
        options: &[usize],
        refusal: Option<&str>,
    ) -> Result<Value> {
        let mut args = vec![self.trial.generation.clone(), self.lanes.to_string()];
        args.extend(options.iter().map(usize::to_string));
        self.trial
            .arm
            .exec_on(db, &self.media, &format!("cell-{op}"), &args, refusal)
    }

    fn incident(&self, c: Loss) -> Result<Value> {
        let db = &self.trial.arm.db;
        self.lose(c)?;
        let sweep = self.call(db, "sweep", &[c.target, 4096], None)?;
        let restarted = self.call(db, "sweep", &[c.target, 4096], None)?;
        self.detach(c.held, true)?;
        self.verify_files()?;
        let back = self.call(db, "return", &[c.held], None)?;
        let row = json!({"mask":c.mask,"first":sweep,"restart":restarted,"back":back});
        self.check_incident(&row, c)?;
        Ok(row)
    }

    fn mixed(&self, paced: bool) -> Result<Value> {
        let a = &self.trial.arm;
        let db = a.root.join(format!("live-{}-{paced}", self.lanes));
        fs::create_dir(&db)?;
        fs::copy(a.db.join("store.qdb"), db.join("store.qdb"))?;
        self.lose(Loss {
            target: 3,
            held: 0,
            mask: 1,
        })?;
        let (idle, busy) = if paced {
            (IDLE as usize, BUSY as usize)
        } else {
            (0, 0)
        };
        let live = self.call(&db, "mixed", &[3, idle, busy], None)?;
        self.detach(0, true)?;
        self.verify_files()?;
        self.trial.retire(&db)?;
        Ok(live)
    }

    pub(super) fn setup(&self) -> Result<(Value, Value)> {
        let a = &self.trial.arm;
        let build = a.exec(
            &a.db,
            "cell-build",
            &[
                self.trial.generation.clone(),
                self.lanes.to_string(),
                self.media.display().to_string(),
            ],
            None,
        )?;
        self.check_build(&build)?;
        self.verify_files()?;
        let probe = self.call(&a.db, "probe", &[], None)?;
        self.check_probe(&probe)?;
        Ok((build, probe))
    }

    pub(super) fn measure(&self, prior: &Value) -> Result<Value> {
        let a = &self.trial.arm;
        let (build, probe) = self.setup()?;
        self.call(&a.db, "sweep", &[1, 0], Some("bounded busy/idle"))?;
        self.call(
            &a.db,
            "sweep",
            &[1, 1, 1_000_000, 2_000_000],
            Some("bounded busy/idle"),
        )?;
        let mut incidents = Vec::new();
        for &case in &self.selected {
            incidents.push(self.incident(case)?);
        }
        self.lose(Loss {
            target: 3,
            held: 0,
            mask: 1,
        })?;
        let watch = self.call(&a.db, "watch", &[250], None)?;
        self.detach(0, true)?;
        self.verify_files()?;
        let mut mixed = json!({});
        for paced in [a.run.reverse, !a.run.reverse] {
            mixed[if paced { "paced" } else { "free" }] = self.mixed(paced)?;
        }
        let final_probe = self.call(&a.db, "probe", &[], None)?;
        let allocated = self.verify_files()?;
        let prices = price::assess(
            prior,
            self.lanes,
            &self.expected,
            allocated,
            self.files.len() as u64,
        )?;
        Ok(
            json!({"lanes":self.lanes,"build":build,"probe":probe,"final":final_probe,
            "invalid_policy_refused":true,"invalid_page_refused":true,"watch":watch,"mixed":mixed,
            "paced_first":a.run.reverse,"incidents":incidents,"modeled_losses":self.expected.len(),
            "allocated_bytes":allocated,"pricing":prices}),
        )
    }
}
