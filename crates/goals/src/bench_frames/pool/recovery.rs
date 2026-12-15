use super::*;

#[derive(Serialize, Clone, Copy, Default)]
struct Cost {
    checked: u64,
    missing: u64,
    damaged: u64,
    created: u64,
    repaired: u64,
    read_bytes: u64,
    written_bytes: u64,
    readback_bytes: u64,
}

impl Trial<'_> {
    pub(super) fn inventory(&self) -> Result<[u64; 8]> {
        let mut allocation = [0; 8];
        for (i, bytes) in allocation.iter_mut().enumerate() {
            let expected = self.items.iter().filter(|o| o.slots.contains(&i));
            let mut observed = 0;
            for file in fs::read_dir(self.slot(i))? {
                let path = file?.path();
                let meta = path.symlink_metadata()?;
                ensure(
                    meta.is_file() && meta.nlink() == 1 && meta.len() <= 9 * 1024 * 1024,
                    "unsafe pool copy",
                )?;
                *bytes += meta.blocks() * 512;
                observed += 1;
            }
            ensure(
                observed == expected.clone().count(),
                "wrong number of pool copies on member",
            )?;
            for o in expected {
                let (hash, len) = sha256_file(&self.slot(i).join(&o.name))?;
                ensure(
                    o.name == format!("{hash}.qpk") && o.bytes == len,
                    "misplaced or corrupt pool copy",
                )?;
            }
        }
        Ok(allocation)
    }

    pub(super) fn rebuild(&self, target: usize, page: usize, balanced: bool) -> Result<Value> {
        // Only remove generated objects just matched to the independent inventory.
        for o in self.items.iter().filter(|o| o.slots.contains(&target)) {
            fs::remove_file(self.slot(target).join(&o.name))?;
        }
        let mut observed = self.member_walk(target, page, balanced, None)?;
        observed["allocated_bytes"] = json!(self.inventory()?[target]);
        Ok(observed)
    }

    pub(super) fn member_walk(
        &self,
        target: usize,
        page: usize,
        balanced: bool,
        withheld: Option<usize>,
    ) -> Result<Value> {
        let mut absent = 0;
        let mut lost = 0;
        ensure(
            fs::read_dir(self.slot(target))?.next().is_none(),
            "member was not emptied",
        )?;
        let mut after = 0;
        let mut reports = Vec::new();
        let mut donors = [0u64; 8];
        let start = Instant::now();
        for batch in self.items.chunks(page) {
            let initial = donors.map(|v| v.to_string()).join(",");
            let mut work = [Cost::default(); 8];
            let mut bytes = 0;
            let mut ranges = 0;
            for o in batch.iter().filter(|o| o.slots.contains(&target)) {
                absent += 1;
                lost += o.bytes;
                let mut order = o.slots;
                order.sort_by_key(|&i| if balanced { donors[i] } else { 0 });
                let donor = order
                    .into_iter()
                    .filter(|&i| i != target)
                    .find(|&i| {
                        if Some(i / 2) == withheld {
                            work[i].checked += 1;
                            work[i].missing += 1;
                            false
                        } else {
                            true
                        }
                    })
                    .expect("at least one surviving copy");
                donors[donor] += o.bytes;
                work[donor].checked += 1;
                work[donor].read_bytes += o.bytes;
                let dest = &mut work[target];
                dest.checked += 1;
                dest.missing += 1;
                dest.created += 1;
                dest.written_bytes += o.bytes;
                dest.readback_bytes += o.bytes;
                bytes += o.bytes;
                ranges += 1;
            }
            let end = batch.last().expect("nonempty page").end;
            let target_text = target.to_string();
            let page_text = page.to_string();
            let after_text = after.to_string();
            let mut args = vec![
                self.catalog,
                Path::new("--tier-pool"),
                self.pool,
                Path::new("--member"),
                Path::new(&target_text),
                Path::new("--ranges"),
                Path::new(&page_text),
                Path::new("--after"),
                Path::new(&after_text),
            ];
            if balanced {
                args.extend([
                    Path::new("--donors"),
                    Path::new("balanced"),
                    Path::new("--donor-load"),
                    Path::new(&initial),
                ]);
            }
            let r = self.case.cli("repair-pool", &args)?;
            let mut expected = json!({"store_id":self.id,"head":self.case.plan.total_commits(),
                "external_ranges":self.inv.ranges,"external_through":self.inv.transactions,
                "external_bytes":self.inv.object_bytes,"after":after,"through":end,
                "next":(end<self.inv.transactions).then_some(end),"member":target,
                "scanned_ranges":batch.len(),"selected_ranges":ranges,"selected_bytes":bytes,
                "source_read_bytes":0,"members":work});
            if balanced {
                expected["donor_load"] = json!(donors);
            }
            ensure(
                r == expected,
                "selective recovery differs from independent route and traffic prediction",
            )?;
            reports.push(r);
            after = end;
        }
        let elapsed = micros(start);
        ensure(
            donors.iter().sum::<u64>() == lost,
            "reconstruction reread a donor or skipped a file",
        )?;
        Ok(
            json!({"member":target,"lost_ranges":absent,"lost_bytes":lost,
            "donor_bytes":donors,"written_bytes":lost,"readback_bytes":lost,
            "elapsed_us":elapsed,"pages":reports}),
        )
    }
}
