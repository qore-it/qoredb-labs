use super::*;

impl Packed<'_> {
    fn call(&self, db: &Path, op: &str, opts: &[usize], fail: Option<&str>) -> Result<Value> {
        let mut args = vec![
            self.token(),
            self.study.lanes.to_string(),
            self.mode().into(),
        ];
        args.extend(opts.iter().map(usize::to_string));
        self.study
            .trial
            .arm
            .exec_on(db, &self.study.media, &format!("pack-{op}"), &args, fail)
    }

    pub(super) fn fault(&self) -> Result<(&PathBuf, usize)> {
        let (path, _) = self
            .shape
            .files
            .iter()
            .max_by_key(|(_, bytes)| bytes.len())
            .ok_or_else(|| invalid("no container to damage"))?;
        let slot = path
            .iter()
            .next()
            .and_then(|d| d.to_str())
            .and_then(|s| s.strip_prefix("slot-"))
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|&s| s < 8)
            .ok_or_else(|| invalid("bad packed slot"))?;
        Ok((path, slot))
    }

    fn damage(&self) -> Result<Value> {
        let s = &self.study;
        let (name, slot) = self.fault()?;
        let path = s.media.join(name);
        let mut data = s.files[name].clone();
        data[0] ^= 0x80;
        let mut out = json!({"path":name});
        for (key, op, extra) in [
            ("whole", "sweep", vec![slot / 2, 4096]),
            ("patch", "patch", vec![slot / 2]),
        ] {
            ensure(
                path.symlink_metadata()?.is_file() && fs::read(&path)? == s.files[name],
                "changed packed fault site",
            )?;
            fs::write(&path, &data)?;
            out[key] = self.call(&s.trial.arm.db, op, &extra, None)?;
            s.verify_files()?;
        }
        Ok(out)
    }

    fn incident(&self, c: Loss, map: u64) -> Result<Value> {
        let s = &self.study;
        let db = &s.trial.arm.db;
        s.lose(c)?;
        let first = self.call(db, "sweep", &[c.target, 4096], None)?;
        let restart = self.call(db, "sweep", &[c.target, 4096], None)?;
        s.detach(c.held, true)?;
        s.verify_files()?;
        let back = self.call(db, "return", &[c.held], None)?;
        let v = json!({"mask":c.mask,"first":first,"restart":restart,"back":back});
        self.check_incident(&v, c, map)?;
        Ok(v)
    }

    fn mixed(&self) -> Result<Value> {
        let s = &self.study;
        let a = &s.trial.arm;
        let db = a.root.join(format!("live-{}-{}", s.lanes, self.mode()));
        fs::create_dir(&db)?;
        fs::copy(a.db.join("store.qdb"), db.join("store.qdb"))?;
        s.lose(Loss {
            target: 3,
            held: 0,
            mask: 1,
        })?;
        let v = self.call(&db, "mixed", &[3, IDLE as usize, BUSY as usize], None)?;
        s.detach(0, true)?;
        s.verify_files()?;
        s.trial.retire(&db)?;
        Ok(v)
    }

    pub(super) fn measure(&self, prior: &Value) -> Result<Value> {
        let s = &self.study;
        let a = &s.trial.arm;
        let args = [
            self.token(),
            s.lanes.to_string(),
            self.mode().into(),
            s.media.display().to_string(),
        ];
        let build = a.exec(&a.db, "pack-build", &args, None)?;
        self.check_build(&build)?;
        s.verify_files()?;
        let wrong = mode(!self.contiguous);
        a.exec_on(
            &a.db,
            &s.media,
            "pack-probe",
            &[self.token(), s.lanes.to_string(), wrong.into()],
            Some("tier object checksum mismatch"),
        )?;
        if self.shape.packs[0].len() > 1 {
            self.call(
                &a.db,
                "sweep",
                &[1, 1],
                Some("extent budget splits first container"),
            )?;
        }
        let probe = self.call(&a.db, "probe", &[], None)?;
        let map = number(&probe, "map_bytes")?;
        self.check_probe(&probe, map, false)?;
        let damage = self.damage()?;
        self.check_damage(&damage, map)?;
        let mut incidents = Vec::new();
        for &c in &s.selected {
            incidents.push(self.incident(c, map)?);
        }
        let live = self.mixed()?;
        let last = self.call(&a.db, "probe", &[], None)?;
        let allocation = s.verify_files()?;
        Ok(
            json!({"lanes":s.lanes,"mode":self.mode(),"containers":self.shape.packs.len(),
            "mode_refused":true,"split_refused":self.shape.packs[0].len()>1,"modeled_losses":s.expected.len(),
            "build":build,"probe":probe,"damage":damage,"incidents":incidents,"mixed":live,"final":last,
            "allocated_bytes":allocation,"pricing":self.price(prior,allocation)?}),
        )
    }
}
