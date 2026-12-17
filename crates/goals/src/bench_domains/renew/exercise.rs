use super::*;
use std::os::unix::fs::MetadataExt;

impl Trial<'_> {
    pub(super) fn prepare(&mut self, base: &Path) -> Result<Value> {
        self.issue(base, "enroll")
    }

    pub(super) fn issue(&mut self, base: &Path, op: &str) -> Result<Value> {
        let a = &mut self.arm;
        let src = base.join(format!("groups-{}/media", a.groups));
        fs::create_dir(&a.root)?;
        a.run.subject.copy(&a.db)?;
        fs::create_dir(&a.tier)?;
        for i in 0..2 * a.groups {
            fs::create_dir(a.tier.join(format!("slot-{i}")))?;
        }
        for name in a
            .plan
            .files
            .keys()
            .map(PathBuf::as_path)
            .chain([Path::new("domain.json")])
        {
            let input = src.join(name);
            ensure(
                input.symlink_metadata()?.is_file(),
                "changed baseline media",
            )?;
            fs::copy(input, a.tier.join(name))?;
        }
        a.complete()?;
        let before = a.db.join("store.qdb").metadata()?;
        let mut issued = a.exec(&a.db, op, &[], None)?;
        let after = a.db.join("store.qdb").metadata()?;
        ensure(
            issued["initial_bytes"] == before.len() && issued["final_bytes"] == after.len(),
            "catalog size changed outside enrollment",
        )?;
        issued["initial_allocated_bytes"] = json!(before.blocks() * 512);
        issued["final_allocated_bytes"] = json!(after.blocks() * 512);
        self.generation = issued["enrollment"]["generation"]
            .as_str()
            .ok_or_else(|| invalid("no enrollment generation"))?
            .to_owned();
        self.check_issue(&issued, op)?;
        Ok(issued)
    }

    pub(super) fn call(&self, op: &str, opts: &[usize]) -> Result<Value> {
        let mut args = vec![self.generation.clone()];
        args.extend(opts.iter().map(usize::to_string));
        self.arm
            .exec(&self.arm.db, &format!("indexed-{op}"), &args, None)
    }

    pub(super) fn authority(
        &self,
        db: &Path,
        op: &str,
        token: Option<&str>,
        fail: bool,
    ) -> Result<Value> {
        let mut args = vec![op.to_string(), db.display().to_string()];
        if let Some(value) = token {
            args.push(value.to_string());
        }
        let raw = process::run(
            self.arm.run.bin.path(),
            &args,
            remaining(self.arm.run)?,
            i32::from(fail),
        )?;
        if fail {
            ensure(
                raw.stdout.is_empty() && raw.stderr.contains("stale domain generation"),
                "wrong revocation refusal",
            )?;
            return Ok(Value::Null);
        }
        Ok(serde_json::from_str(&raw.stdout)?)
    }

    pub(super) fn retire(&self, db: &Path) -> Result<()> {
        ensure(
            self.authority(db, "revoke", Some(&self.generation), false)?
                == json!({"command":"revoke","revoked":self.generation}),
            "wrong generation retired",
        )?;
        ensure(
            self.authority(db, "generation", None, false)?
                == json!({"command":"generation","generation":null}),
            "retired root still present",
        )?;
        self.arm.exec(
            db,
            "indexed-probe",
            std::slice::from_ref(&self.generation),
            Some("missing domain index"),
        )?;
        Ok(())
    }

    pub(super) fn admission(&self) -> Result<()> {
        let a = &self.arm;
        let wrong = if self.generation.starts_with('0') {
            "1"
        } else {
            "0"
        }
        .repeat(64);
        a.exec(
            &a.db,
            "indexed-probe",
            std::slice::from_ref(&wrong),
            Some("stale domain generation"),
        )?;
        self.authority(&a.db, "revoke", Some(&wrong), true)?;
        ensure(
            self.authority(&a.db, "generation", None, false)?
                == json!({"command":"generation","generation":self.generation}),
            "missing published generation",
        )?;
        a.exec(&a.db, "enroll", &[], Some("domain index already enrolled"))?;
        a.exec(
            &a.db,
            "indexed-resume",
            &[self.generation.clone(), "1".into(), "0".into(), "1".into()],
            Some("expected a domain extent boundary"),
        )?;
        Ok(())
    }

    pub(super) fn start_loss(&self, t: usize, h: usize) -> Result<()> {
        losses::move_group(&self.arm, h, false)?;
        losses::erase(&self.arm, t)
    }
    pub(super) fn restore(&self, h: usize) -> Result<()> {
        losses::move_group(&self.arm, h, true)?;
        self.arm.complete()?;
        Ok(())
    }

    fn damage(&self) -> Result<Value> {
        let a = &self.arm;
        let t = a.groups - 1;
        let end = a.run.subject.inventory.transactions.to_string();
        let opts = [self.generation.clone(), t.to_string(), "0".into(), end];
        self.start_loss(t, 0)?;
        a.exec(
            &a.db,
            "indexed-resume",
            &opts,
            Some("staged tier file missing or changed length"),
        )?;
        let restore = self.call("repair", &[t, 0, 0, 4096])?;
        self.check_full(&restore, t, 0)?;
        let (name, bytes) = self.fault_site()?;
        let mut bad = bytes.clone();
        bad[0] ^= 1;
        let path = a.tier.join(name);
        fs::write(&path, &bad)?;
        a.exec(
            &a.db,
            "indexed-resume",
            &opts,
            Some("previous target changed"),
        )?;
        ensure(
            fs::read(path)? == bad,
            "prefix check rewrote rather than refused stale bytes",
        )?;
        let heal = self.call("repair", &[t, 0, 0, 4096])?;
        self.restore(0)?;
        Ok(json!({"missing_refused":true,"changed_refused":true,"bytes":bytes.len(),"heal":heal}))
    }

    fn mixed(&self, resume: bool) -> Result<Value> {
        let a = &self.arm;
        let t = a.groups - 1;
        self.start_loss(t, 0)?;
        let first = self.call("repair", &[t, 0, 0, 1])?;
        let name = if resume { "continuation" } else { "repeat" };
        let db = a.root.join(name);
        fs::create_dir(&db)?;
        fs::copy(a.db.join("store.qdb"), db.join("store.qdb"))?;
        let mut opts = vec![self.generation.clone(), t.to_string(), "0".into()];
        if resume {
            opts.extend(["resume".to_string(), self.geometry.ends[0].to_string()]);
        } else {
            opts.push("on".into());
        }
        let run = a.exec(&db, "indexed-mixed", &opts, None)?;
        self.retire(&db)?;
        self.restore(0)?;
        Ok(json!({"first":first,"run":run,"retired":true}))
    }

    pub(super) fn measure(&mut self, base: &Path, control: &Binary) -> Result<Value> {
        let issued = self.prepare(base)?;
        let a = &self.arm;
        let native = if a.groups == 4 {
            native::measure(a, control)?
        } else {
            Value::Null
        };
        self.admission()?;
        let probe = self.call("probe", &[])?;
        self.arm.map_bytes = number(&probe, "map_bytes")?;
        self.check_probe(&probe, 0, 0)?;
        let a = &self.arm;
        let damaged = self.damage()?;
        let mut incidents = Vec::new();
        let mut degraded = Vec::new();
        for target in 0..a.groups {
            for held in 0..a.groups {
                if target == held {
                    continue;
                }
                self.start_loss(target, held)?;
                if target < held {
                    let v = self.call("probe", &[])?;
                    self.check_probe(&v, 1 << held, (1 << target) | (1 << held))?;
                    degraded.push(v);
                }
                let full = self.call("repair", &[target, held, 0, 4096])?;
                self.check_full(&full, target, held)?;
                self.restore(held)?;
                self.start_loss(target, held)?;
                let first = self.call("repair", &[target, held, 0, 1])?;
                let resume =
                    self.call("resume", &[target, held, self.geometry.ends[0] as usize])?;
                self.restore(held)?;
                let back = self.call("return", &[held])?;
                let incident = json!({"full":full,"first":first,"resume":resume,"back":back});
                self.check_incident(&incident, target, held)?;
                incidents.push(incident);
            }
        }
        let resumed_first = a.run.reverse ^ (a.groups % 2 == 1);
        let first = self.mixed(resumed_first)?;
        let second = self.mixed(!resumed_first)?;
        let (fresh, continued) = if resumed_first {
            (second, first)
        } else {
            (first, second)
        };
        self.retire(&a.db)?;
        let mut item = json!({"groups":a.groups,"enroll":issued,"probe":probe,
            "allocated_bytes":a.complete()?,
            "full_map_bytes":self.baseline["healthy"]["map_bytes"],
            "refusals":{"wrong_epoch":true,"duplicate":true,"split":true,"wrong_revoke":true,"revoked":true},
            "damaged":damaged,"native":native,"degraded":degraded,"incidents":incidents,
            "mixed":{"continued_first":resumed_first,"from_zero":fresh,"continued":continued}});
        item["pricing"] = self.price(&item)?;
        Ok(item)
    }
}
