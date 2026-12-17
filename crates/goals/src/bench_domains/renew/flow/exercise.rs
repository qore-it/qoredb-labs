use super::*;

impl Trial<'_> {
    fn flow_incident(&self, c: Case) -> Result<Value> {
        let a = &self.arm;
        let (t, h) = (c.target, c.held);
        let after = self.geometry.ends[c.completed - 1];
        self.start_loss(t, h)?;
        let first = self.call("repair", &[t, h, 0, c.completed])?;
        let mut args = vec![self.generation.clone(), t.to_string(), h.to_string()];
        let op = format!("indexed-{}", c.action());
        let resumed = if c.mixed() {
            let db = a.root.join(format!("mixed-{}-{}", c.completed, c.mode));
            fs::create_dir(&db)?;
            fs::copy(a.db.join("store.qdb"), db.join("store.qdb"))?;
            args.push(if c.mode == "direct" { "resume" } else { c.mode }.to_string());
            args.push(after.to_string());
            let result = a.exec(&db, &op, &args, None)?;
            self.retire(&db)?;
            result
        } else {
            args.push(after.to_string());
            if c.mode != "direct" {
                args.push(c.mode.to_string());
            }
            a.exec(&a.db, &op, &args, None)?
        };
        self.restore(h)?;
        let back = self.call("return", &[h])?;
        Ok(json!({"mode":c.mode,"terminal":c.late,"first":first,"restart":resumed,"back":back}))
    }

    fn challenge_peer(&self) -> Result<Value> {
        let a = &self.arm;
        let end = a.run.subject.inventory.transactions.to_string();
        let args = |boundary: &str, mode: &str| {
            [
                self.generation.clone(),
                "3".into(),
                "0".into(),
                boundary.into(),
                mode.into(),
            ]
        };
        self.start_loss(3, 0)?;
        for mode in ["raw", "digest"] {
            a.exec(
                &a.db,
                "indexed-flow",
                &args("1", mode),
                Some("expected a domain extent boundary"),
            )?;
            a.exec(
                &a.db,
                "indexed-flow",
                &args(&end, mode),
                Some("staged tier file missing or changed length"),
            )?;
        }
        let restored = self.call("repair", &[3, 0, 0, 4096])?;
        self.check_full(&restored, 3, 0)?;
        let (name, original) = self.fault_site()?;
        let path = a.tier.join(name);
        let mut bad = original.clone();
        bad[0] ^= 0x20;
        fs::write(&path, &bad)?;
        for mode in ["raw", "digest"] {
            a.exec(
                &a.db,
                "indexed-flow",
                &args(&end, mode),
                Some("target reader rejected previous file"),
            )?;
            ensure(fs::read(&path)? == bad, "target reader wrote a failed file")?;
        }
        let healed = self.call("repair", &[3, 0, 0, 4096])?;
        self.restore(0)?;
        Ok(json!({"missing":2,"changed":2,"split":2,"restored":restored,"healed":healed}))
    }

    pub(super) fn exercise_flow(
        &mut self,
        base: &Path,
        control: &Binary,
        schedule: &[Case],
    ) -> Result<Value> {
        let issued = self.prepare(base)?;
        self.admission()?;
        let probe = self.call("probe", &[])?;
        self.arm.map_bytes = number(&probe, "map_bytes")?;
        self.check_probe(&probe, 0, 0)?;
        let a = &self.arm;
        let native = native::measure_at(a, control, a.plan.roles.len())?;
        let fault = self.challenge_peer()?;
        let mut runs = Vec::new();
        let mut seen = BTreeSet::new();
        for &c in schedule {
            let v = self.flow_incident(c)?;
            self.verify_incident(c, &v, &mut seen)?;
            runs.push(v);
        }
        let final_probe = self.call("probe", &[])?;
        self.retire(&a.db)?;
        a.exec(
            &a.db,
            "indexed-flow",
            &[
                self.generation.clone(),
                "3".into(),
                "0".into(),
                a.run.subject.inventory.transactions.to_string(),
                "digest".into(),
            ],
            Some("missing domain index"),
        )?;
        Ok(
            json!({"enroll":issued,"probe":probe,"final":final_probe,"revoked":true,
            "faults":fault,"native_terminal":native,"cases":runs,"allocated_bytes":a.complete()?}),
        )
    }
}
