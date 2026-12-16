use super::*;

#[derive(Serialize)]
pub(super) struct Rebuild {
    group: usize,
    withhold: usize,
    pub triple: Work,
    pub coded: Work,
}

#[derive(Default, Serialize)]
pub(super) struct Work {
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
    pub catalog_passes: u64,
    pub source_to_target: [[u64; 8]; 8],
    pub(super) elapsed_us: u64,
    pub(super) commands: Vec<Value>,
}

#[derive(Default, Serialize, Clone, Copy)]
pub(super) struct Member {
    pub checked: u64,
    pub missing: u64,
    pub damaged: u64,
    pub created: u64,
    pub repaired: u64,
    pub read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
}

impl Pair<'_> {
    pub(super) fn rebuild(&self, group: usize, withhold: usize, page: usize) -> Result<Rebuild> {
        let t = &self.reference;
        let first = group * 2;
        let base = withhold * 2;
        // Only the names just verified on these private generated placements.
        for o in t.items {
            for i in o.slots.into_iter().filter(|&s| s / 2 == group) {
                fs::remove_file(t.slot(i).join(&o.name))?;
            }
            let slot = roles(o)
                .into_iter()
                .find(|s| s / 2 == group)
                .expect("group shard");
            fs::remove_file(self.slot(slot).join(name(o)))?;
        }
        for i in base..base + 2 {
            fs::rename(t.slot(i), t.pool.join(format!("absent-{i}")))?;
            fs::create_dir(t.slot(i))?;
            fs::rename(self.slot(i), self.code.join(format!("absent-{i}")))?;
        }
        let run = (|| -> Result<(Work, Work)> {
            let triple = || {
                let mut work = Work {
                    catalog_passes: 2,
                    ..Default::default()
                };
                for slot in first..first + 2 {
                    let r = t.member_walk(slot, page, true, Some(withhold))?;
                    let lost = r["lost_bytes"].as_u64().expect("checked repair cost");
                    let donors: [u64; 8] = serde_json::from_value(r["donor_bytes"].clone())?;
                    for (i, n) in donors.into_iter().enumerate() {
                        work.source_to_target[i][slot] = n;
                    }
                    work.read_bytes += lost;
                    work.written_bytes += lost;
                    work.readback_bytes += lost;
                    work.elapsed_us += r["elapsed_us"].as_u64().expect("elapsed");
                    work.commands.push(r);
                }
                Ok::<_, GoalError>(work)
            };
            let code = || {
                Trial {
                    case: t.case,
                    id: t.id,
                    catalog: self.catalog,
                    pool: self.code,
                    inv: t.inv,
                    items: t.items,
                }
                .repair_code(group, withhold, page)
            };
            if group < withhold {
                Ok((triple()?, code()?))
            } else {
                let coded = code()?;
                Ok((triple()?, coded))
            }
        })();
        for i in base..base + 2 {
            fs::remove_dir(t.slot(i))?;
            fs::rename(t.pool.join(format!("absent-{i}")), t.slot(i))?;
            fs::rename(self.code.join(format!("absent-{i}")), self.slot(i))?;
        }
        let (triple, coded) = run?;
        t.inventory()?;
        self.inventory()?;
        Ok(Rebuild {
            group,
            withhold,
            triple,
            coded,
        })
    }
}

impl Trial<'_> {
    pub(super) fn repair_code(&self, group: usize, withhold: usize, page: usize) -> Result<Work> {
        let t = self;
        let mut work = Work {
            catalog_passes: 1,
            ..Default::default()
        };
        let mut after = 0;
        let start = Instant::now();
        let units = inventory::extents::units(t.inv);
        let mut first = 0;
        for last in inventory::extents::boundaries(t.inv, page)? {
            let chunk = &t.items[first..last];
            let mut members = [Member::default(); 8];
            let mut written = std::collections::BTreeSet::new();
            for (index, o) in chunk.iter().enumerate() {
                let len = o.bytes.div_ceil(2);
                let slots = roles(o);
                let dst = slots
                    .into_iter()
                    .find(|i| i / 2 == group)
                    .expect("one shard per pair");
                for slot in slots {
                    if slot / 2 == withhold {
                        continue;
                    }
                    let bill = &mut members[slot];
                    bill.checked += 1;
                    if slot == dst {
                        bill.missing += 1;
                        bill.created += u64::from(written.insert((units[first + index], slot)));
                        bill.written_bytes += len;
                        bill.readback_bytes += len;
                        work.written_bytes += len;
                        work.readback_bytes += len;
                    } else {
                        bill.read_bytes += len;
                        work.read_bytes += len;
                        work.source_to_target[slot][dst] += len;
                    }
                }
            }
            let end = chunk.last().expect("nonempty page").end;
            let r = t.case.cli(
                "repair-code",
                &[
                    self.catalog,
                    Path::new("--tier-code"),
                    self.pool,
                    Path::new("--group"),
                    Path::new(&group.to_string()),
                    Path::new("--withhold"),
                    Path::new(&withhold.to_string()),
                    Path::new("--ranges"),
                    Path::new(&page.to_string()),
                    Path::new("--after"),
                    Path::new(&after.to_string()),
                ],
            )?;
            ensure(
                r == json!({"store_id":t.id,"head":t.case.plan.total_commits(),"external_through":t.inv.transactions,
                "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"after":after,"through":end,
                "next":(end<t.inv.transactions).then_some(end),"group":group,"withhold":withhold,
                "scanned_ranges":chunk.len(),"shard_bytes":share(chunk),"source_read_bytes":0,
                "pair_checks":chunk.len(),"pair_rejections":0,"members":members}),
                "coded reconstruction differs from the predicted placement or charges",
            )?;
            work.commands.push(r);
            after = end;
            first = last;
        }
        work.elapsed_us = micros(start);
        Ok(work)
    }
}
