use super::*;

impl Packed<'_> {
    /// The first symbol of a packed file can occur in a cold boundary read.
    fn damage_open(&self, v: &Value, file: &Path, slot: usize) -> Result<()> {
        let a = &self.study.trial.arm;
        let g = &self.study.trial.geometry;
        let lanes = self.study.lanes;
        let mut slots = [0u64; 12];
        let mut parts = [0u64; 8];
        let mut reads = 0;
        let mut rejected = 0;
        let count = a.plan.roles.len();
        for i in [0, count - 1] {
            let pack = if i == 0 {
                &self.shape.packs[0]
            } else {
                self.shape.packs.last().expect("packs")
            };
            let after = if pack.start == 0 {
                0
            } else {
                g.ends[pack.start - 1]
            };
            let touches =
                file.file_name().and_then(|s| s.to_str()) == Some(&format!("{after:016x}.qpc"));
            let mut bad = None;
            let size = a.plan.objects[i].length.div_ceil(2);
            for (role, &s) in a.plan.roles[i].iter().enumerate() {
                let start = (after as usize / 6..i)
                    .filter(|&k| a.plan.roles[k].contains(&s))
                    .map(|k| a.plan.objects[k].length.div_ceil(2))
                    .sum::<u64>();
                if touches && s == slot && start == 0 {
                    bad = Some(role);
                }
                for (lane, bytes) in parts.iter_mut().enumerate().take(lanes) {
                    let through = |at: u64| at.saturating_sub(lane as u64).div_ceil(lanes as u64);
                    *bytes += through(start + size) - through(start);
                }
                slots[s] += size;
                reads += 1;
                if role == 1 && bad.is_none() {
                    break;
                }
                if role == 2 {
                    rejected += if bad == Some(0) { 2 } else { 1 };
                    break;
                }
            }
        }
        let bytes = slots.iter().sum::<u64>();
        ensure(
            v["cold"]
                == json!({"reads":reads,"read_bytes":bytes,"checks":2+rejected,"rejected":rejected,
            "missing":0,"bad_length":0,"slot_bytes":slots})
                && v["open_cells"]
                    == json!({
                "reads":reads*lanes,"read_bytes":bytes,"lane_bytes":parts}),
            "incorrect damaged boundary requests",
        )
    }

    pub(in super::super) fn check_damage(&self, v: &Value, map: u64) -> Result<()> {
        let s = &self.study;
        let (name, slot) = self.fault()?;
        ensure(v["path"] == json!(name), "wrong container fault target")?;
        for (label, op) in [("whole", "sweep"), ("patch", "patch")] {
            let actual = &v[label];
            self.envelope(actual, op, map, None)?;
            self.damage_open(actual, name, slot)?;
            let clone =
                (op == "patch").then(|| actual["sweep"]["work"]["reflink"]["cloned_files"] == 1);
            let damaged = billing::damage(
                &s.trial.arm,
                &self.shape,
                s.lanes,
                self.contiguous,
                name,
                clone,
            )?;
            let mut expected = self.bill(Loss {
                target: slot / 2,
                held: (slot / 2 + 1) % 4,
                mask: 0,
            })?;
            for key in [
                "damaged_parts",
                "repaired",
                "donor_reads",
                "donor_bytes",
                "written_bytes",
                "readback_bytes",
                "links",
            ] {
                expected[key] = damaged[key].clone();
            }
            if clone.is_some() {
                expected["reflink"] = damaged["reflink"].clone();
            }
            expected["peak_turn_bytes"] = json!(
                number(&expected, "peak_turn_bytes")?.max(number(&damaged, "peak_turn_bytes")?)
            );
            self.work(actual, &expected, false)?;
        }
        Ok(())
    }
}
