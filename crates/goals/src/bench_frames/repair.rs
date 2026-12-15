//! Reconstruct empty directories, then exercise protection with foreground writes.
use super::*;
mod live;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "operations",
    "payload-bytes",
    "partition-rows",
    "ranges",
    "mirror-ms",
    "repetitions",
    "tier-work",
];

#[derive(Serialize)]
struct Recovery {
    repetition: usize,
    mode: &'static str,
    pages: usize,
    page_reports: Vec<Value>,
    verification_us: u64,
    separate_read_bytes: u64,
    recovery_us: u64,
    primary_read_bytes: u64,
    mirror_read_bytes: u64,
    total_read_bytes: u64,
    written_bytes: u64,
    recheck_bytes: u64,
    replay_bytes: u64,
    allocated_bytes: u64,
}

struct Trial<'a> {
    study: Study<'a>,
    inv: &'a Inventory,
    catalog_sha256: &'a str,
}

impl Trial<'_> {
    fn clone_catalog(&self, name: &str) -> Result<PathBuf> {
        let dir = fresh_work(&self.study.case.dir.join(name))?;
        let catalog = dir.join("store.qdb");
        fs::copy(self.study.case.dir.join("indexed/store.qdb"), &catalog)?;
        ensure(
            sha256_file(&catalog)?.0 == self.catalog_sha256,
            "catalog copy differs from the indexed seed",
        )?;
        Ok(dir)
    }

    fn inventory(&self, dir: &Path) -> Result<u64> {
        let actual = inventory::inspect(dir, self.study.id, self.study.case.plan.operations)?;
        ensure(
            actual.manifest_sha256 == self.inv.manifest_sha256
                && actual.objects == self.inv.objects
                && actual.sizes == self.inv.sizes
                && actual.object_bytes == self.inv.object_bytes,
            "reconstructed objects differ from the original inventory",
        )?;
        Ok(actual.allocated_bytes)
    }

    fn recover(
        &self,
        root: &Path,
        primary: &Path,
        page: usize,
        rebuild: bool,
    ) -> Result<Vec<Value>> {
        let mut after = 0;
        let mut reports = Vec::new();
        for chunk in self.inv.objects.chunks(page) {
            let end = chunk[chunk.len() - 1].1;
            let bytes = chunk
                .iter()
                .map(|(_, end)| self.inv.sizes[*end as usize - 1].1)
                .sum::<u64>();
            let copies = if rebuild { chunk.len() as u64 } else { 0 };
            let charge = if rebuild { bytes } else { 0 };
            let r = self.study.case.cli(
                "repair-tier",
                &[
                    root,
                    Path::new("--tier-dir"),
                    primary,
                    Path::new("--mirror-dir"),
                    &self.study.objects,
                    Path::new("--ranges"),
                    Path::new(&page.to_string()),
                    Path::new("--after"),
                    Path::new(&after.to_string()),
                ],
            )?;
            let next = (end < self.inv.transactions).then_some(end);
            ensure(
                r == json!({
                    "store_id":self.study.id,"head":self.study.case.plan.operations,
                    "external_through":self.inv.transactions,"external_ranges":self.inv.ranges,
                    "external_bytes":self.inv.object_bytes,"after":after,"through":end,"next":next,
                    "checked_ranges":chunk.len(),"primary_read_bytes":bytes,"mirror_read_bytes":bytes,
                    "written_bytes":charge,"created":0,"repaired_primary":copies,"repaired_mirror":0
                }),
                "offline repair returned an unexpected cursor, identity or byte charge",
            )?;
            reports.push(r);
            after = end;
        }
        Ok(reports)
    }

    fn rebuild(&self, repetition: usize, separate: bool, page: usize) -> Result<Recovery> {
        let mode = if separate { "separate" } else { "shared" };
        let name = format!("recover-{repetition}-{mode}");
        let case = self.study.case;
        let root = self.clone_catalog(&name)?;
        let target = fresh_work(&case.dir.join(format!("{name}-objects")))?;
        let bytes = self.inv.object_bytes;
        let (verification_us, separate_read_bytes) = if separate {
            let start = Instant::now();
            self.inventory(&self.study.objects)?;
            (micros(start), bytes)
        } else {
            (0, 0)
        };
        let start = Instant::now();
        let page_reports = self.recover(&root, &target, page, true)?;
        let recovery_us = micros(start);
        let total = |key: &str| {
            page_reports
                .iter()
                .map(|r| r[key].as_u64().expect("verified page"))
                .sum::<u64>()
        };
        let written_bytes = total("written_bytes");
        let primary_read_bytes = total("primary_read_bytes");
        let mirror_read_bytes = total("mirror_read_bytes");
        ensure(written_bytes == bytes, "not all objects were recovered")?;
        let allocated_bytes = self.inventory(&target)?;
        self.recover(&root, &target, 256, false)?;
        let restored = Study {
            case,
            id: self.study.id,
            objects: target,
        };
        let (mut service, mut c) = restored.start(&root, &name, "frame", true, false, None)?;
        let before = restored.status(&mut c, "frame", self.inv)?;
        ensure(
            before.through == self.inv.transactions
                && before.whole_reads == 0
                && before.frame_reads == 0,
            "restored catalog lacks complete proof coverage or has charged reads",
        )?;
        case.history(&mut c, self.study.id, 0, 0)?;
        let after = restored.status(&mut c, "frame", self.inv)?;
        ensure(
            after.durable() == before.durable()
                && after.frame_reads == 0
                && after.whole_bytes >= 2 * bytes,
            "whole replay or audit missing on the rebuilt primary",
        )?;
        case.stop(&mut service, &mut c)?;
        Ok(Recovery {
            repetition,
            mode,
            pages: page_reports.len(),
            page_reports,
            verification_us,
            separate_read_bytes,
            recovery_us,
            primary_read_bytes,
            mirror_read_bytes,
            total_read_bytes: primary_read_bytes + mirror_read_bytes + separate_read_bytes,
            written_bytes,
            recheck_bytes: 2 * bytes,
            replay_bytes: after.whole_bytes,
            allocated_bytes,
        })
    }
}

impl Study<'_> {
    pub(super) fn full_copy_control(&self, inv: &Inventory, page: usize) -> Result<Value> {
        let digest = sha256_file(&self.case.dir.join("indexed/store.qdb"))?.0;
        let trial = Trial {
            study: Study {
                case: self.case,
                id: self.id,
                objects: self.objects.clone(),
            },
            inv,
            catalog_sha256: &digest,
        };
        let root = trial.clone_catalog("standby-catalog")?;
        let standby = fresh_work(&self.case.dir.join("standby-objects"))?;
        let preparation = trial.recover(&root, &standby, page, true)?;
        let allocated = trial.inventory(&standby)?;
        let recovery = trial.rebuild(1, false, page)?;
        Ok(
            json!({"standby_pages":preparation,"standby_allocated_bytes":allocated,"recovery":recovery}),
        )
    }
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let page = number(cli, "ranges", 16)?;
    let interval = number(cli, "mirror-ms", 5)?;
    ensure(
        (1..=256).contains(&page) && (1..=100).contains(&interval),
        "expected 1..=256 ranges per repair page and 1..=100 mirror milliseconds",
    )?;
    let (mut case, objects, repetitions) = configure(cli)?;
    let plan = case.plan;
    let mut setup = None;
    let mut catalog_sha256 = None;
    let mut offline = Vec::new();
    let mut foreground = Vec::new();
    let result = (|| -> Result<()> {
        let (id, _) = case.seed()?;
        let study = Study {
            case: &case,
            id,
            objects: objects.clone(),
        };
        let inv = &setup.insert(study.setup()?).inventory;
        ensure(
            inv.ranges >= 3,
            "bench-repair needs at least three external ranges; reduce --partition-rows",
        )?;
        let digest = catalog_sha256.insert(sha256_file(&case.dir.join("indexed/store.qdb"))?.0);
        let trial = Trial {
            study,
            inv,
            catalog_sha256: digest,
        };
        for i in 1..=repetitions {
            for separate in [i % 2 == 1, i % 2 == 0] {
                offline.push(trial.rebuild(i, separate, page)?);
            }
        }
        case.plan.clients = 2;
        let trial = Trial {
            study: Study {
                case: &case,
                id,
                objects: objects.clone(),
            },
            inv,
            catalog_sha256: digest,
        };
        for i in 1..=repetitions {
            let mut order = ["off", "verify", "repair"];
            order.rotate_left((i - 1) % 3);
            for mode in order {
                foreground.push(trial.foreground(i, mode, interval as u64)?);
            }
        }
        trial.inventory(&objects)?;
        ensure(
            sha256_file(&case.dir.join("indexed/store.qdb"))?.0 == *digest,
            "original catalog changed",
        )
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let medians = result.is_ok().then(|| live::medians(&foreground, &offline));
    let report = json!({"schema":"qoredb-goals/bench-repair/v1","status":status,"qualification":"none",
        "binary":case.bin.artifact(),"seed":plan.row(),"workload":Workload{clients:2,..plan}.row(),
        "partition":case.policy,"objects":objects,"indexed_sha256":catalog_sha256,"setup":setup,
        "ranges":page,"mirror_ms":interval,"repetitions":repetitions,"rebuild":offline,"foreground":foreground,
        "medians":medians,"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        if let Some(v) = medians {
            let stat = |mode: &str, key: &str| v[mode][key].as_f64().expect("numeric comparison");
            println!(
                "Rebuild · separate {} B / shared {} B read · {} B written per arm",
                stat("separate", "read_bytes"),
                stat("shared", "read_bytes"),
                stat("shared", "written_bytes")
            );
            for name in ["off", "verify", "repair"] {
                println!(
                    "{name} · {:.1} commits/s · commit p95 {} us · pinned point p95 {} us · {} of {} repairs during load · {} B outstanding",
                    stat(name, "commits_per_s"),
                    stat(name, "commit_p95_us"),
                    stat(name, "point_p95_us"),
                    stat(name, "repaired_during"),
                    stat(name, "repaired_primary"),
                    stat(name, "missing_bytes_after")
                );
            }
        }
        if let Err(e) = &result {
            eprintln!("benchmark failure: {e}");
        }
        println!("{status} · generated local history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
