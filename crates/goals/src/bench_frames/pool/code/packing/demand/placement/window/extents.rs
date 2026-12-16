//! Compare actual files, scheduling and deadline pressure independently.
use super::*;
use inventory::extents as media;
mod billing;
mod damage;
mod planning;
mod reflink;
mod staging;
mod workers;
pub(super) use workers::Policy;

pub(in crate::bench_frames::pool::code::packing) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "budget",
    "sizes",
    "seed-package",
    "profile",
    "payload-bytes",
    "small-bytes",
    "rounds",
    "ranges",
    "order",
    "backlog",
    "protection-ms",
    "policy",
    "scrub-ms",
    "extent-ranges",
    "batch",
    "lanes",
    "damage-repair",
];

#[derive(Serialize)]
pub(super) struct Options {
    pub width: usize,
    pub batch: usize,
    pub lanes: usize,
    pub scrub: scrub::Config,
    #[serde(skip_serializing_if = "reflink::Mode::is_whole")]
    pub damage: reflink::Mode,
}

impl Options {
    pub fn parse(cli: &Cli, budget: &limits::Budget, n: usize) -> Result<Self> {
        let damage = reflink::Mode::parse(cli.flags.get("damage-repair"))?;
        let scrub = scrub::Config::load(cli, budget, n)?;
        let width = number(cli, "extent-ranges", 16)?;
        ensure(
            (2..=256).contains(&width),
            "--extent-ranges must be 2..=256",
        )?;
        let batch = number(cli, "batch", (256 / width).min(4))?;
        ensure(
            (1..=256 / width).contains(&batch),
            "--batch times --extent-ranges must be 1..=256",
        )?;
        let lanes = number(cli, "lanes", batch.min(4))?;
        ensure(
            (1..=batch.min(8)).contains(&lanes),
            "--lanes must be 1..=min(batch,8)",
        )?;
        Ok(Self {
            width,
            batch,
            lanes,
            scrub,
            damage,
        })
    }
}

#[derive(Serialize)]
pub(super) struct Shape {
    pub width: usize,
    pub counts: Vec<usize>,
    pub groups: Vec<media::Group>,
}

impl Shape {
    pub fn new(control: &Inventory, s: &Schedule, width: usize) -> Result<Self> {
        let objects = media::originals(control);
        let roles = media::roles_for(&objects, s.mode, &s.widths)?;
        let counts = media::counts(&s.lengths, s.backlog, width);
        let groups = media::plan(&objects, &roles, &counts)?;
        Ok(Self {
            width,
            counts,
            groups,
        })
    }

    pub fn boundary(&self, k: usize) -> bool {
        k == 0 || self.groups.iter().any(|g| g.first + g.count == k)
    }

    pub fn files(&self, from: usize, to: usize) -> u64 {
        self.groups
            .iter()
            .filter(|g| g.first >= from && g.first + g.count <= to)
            .map(|g| g.lengths.iter().filter(|n| **n > 0).count() as u64)
            .sum()
    }

    pub fn layout(&self, id: StoreId, head: usize, end: usize, s: &Schedule) -> Value {
        let section = &s.lengths[..end];
        let groups = self
            .groups
            .iter()
            .filter(|g| g.first + g.count <= end)
            .count();
        let half: u64 = section.iter().map(|n| n.div_ceil(2)).sum();
        json!({"store_id":id,"head":head,"external_through":end*WIDTH,"external_ranges":end,
            "external_bytes":section.iter().sum::<u64>(),"width":self.width,"durable":end!=0,
            "extents":groups,"files":self.files(0,end),"coded_bytes":4*half,"marker_bytes":if end==0{0}else{64},
            "reference_bytes":76*end})
    }

    pub fn verify_transfer(
        &self,
        reported: &Value,
        s: &Schedule,
        id: StoreId,
        start: usize,
        end: usize,
    ) -> Result<()> {
        let mut transfers = 0;
        let mut ranges = 0;
        let mut bytes = 0;
        for g in &self.groups {
            if g.first >= start && g.first < end {
                transfers += 1;
                ranges = ranges.max(g.count);
                bytes = bytes.max(s.lengths[g.first..g.first + g.count].iter().sum::<u64>());
            }
        }
        let want = json!({"store_id":id,"head":(end+1)*WIDTH,"transfers":transfers,
            "max_transfer_ranges":ranges,"max_transfer_bytes":bytes,"scrub_batch":0,"scrub_lanes":0,
            "turns":0,"units":0,"max_batch_units":0,"max_live_lanes":0,"max_batch_bytes":0,
            "scrub_us":0,"max_scrub_us":0});
        ensure(
            *reported == want,
            "extent transfer bounds or worker counters changed",
        )
    }
}

fn inspect_layout(
    study: &Study<'_>,
    id: StoreId,
    r: &Observation,
    label: &str,
    victim: damage::Victim,
) -> Result<Value> {
    let inv = &r.inventory;
    let items = model::objects(inv)?;
    let t = Trial {
        case: study.case,
        id,
        catalog: &study.case.dir.join(label),
        pool: &study.root.join(label),
        inv,
        items: &items,
    };
    let files = r
        .extent
        .as_ref()
        .map_or(4 * inv.ranges, |e| e.files(0, items.len()));
    let fracture = damage::test(&t, study.page, victim)?;
    let mut billed = Vec::new();
    for pass in &r.repairs {
        let bill = serde_json::to_value(pass)?;
        let g = bill["group"].as_u64().expect("verified group") as usize;
        let replacements = r.extent.as_ref().map_or(inv.ranges, |e| {
            e.groups
                .iter()
                .map(|unit| {
                    unit.lengths[2 * g..2 * g + 2]
                        .iter()
                        .filter(|&&n| n > 0)
                        .count() as u64
                })
                .sum()
        });
        billed.push(replacements);
    }
    Ok(
        json!({"files":files,"allocated_bytes":inv.allocated_bytes,"catalog_bytes":r.row["catalog_bytes"],
        "coded_bytes":r.row["coded_bytes"],"replacements":billed,"damage":fracture,
        "proof_bytes_per_pass":r.passes[0].proof_touch_bytes,"shard_bytes_per_pass":r.passes[0].read_bytes,
        "restart_us":r.growth.restart_us,"max_local_bytes":r.growth.max_local_bytes,
        "max_protection_us":r.row["max_protection_us"],"publication_us":r.growth.writer_us,
        "max_publication_us":r.growth.max_writer_us}),
    )
}

pub(super) fn compare(
    config: &Options,
    s: &Study<'_>,
    id: StoreId,
    a: &Observation,
    b: &Observation,
) -> Result<Value> {
    ensure(
        a.inventory.manifest_sha256 == b.inventory.manifest_sha256
            && a.inventory.code_slots == b.inventory.code_slots
            && a.schedule.loads == b.schedule.loads
            && a.schedule.plan == b.schedule.plan
            && a.passes[0].read_bytes == b.passes[0].read_bytes
            && a.row["required_link_bps"] == b.row["required_link_bps"]
            && a.row["coded_bytes"] == b.row["coded_bytes"],
        "an extent changed the logical history, placement, spans or direct links",
    )?;
    let victim = damage::worst(&b.inventory)?;
    let original = inspect_layout(s, id, a, config.scrub.policy, victim)?;
    let grouped = inspect_layout(s, id, b, "grouped", victim)?;
    let mut policies = vec![
        Policy {
            label: "single",
            batch: 1,
            lanes: 1,
            grouped: false,
        },
        Policy {
            label: "batch",
            batch: config.width * config.batch,
            lanes: config.lanes,
            grouped: false,
        },
        Policy {
            label: "extent",
            batch: config.batch,
            lanes: 1,
            grouped: true,
        },
    ];
    if config.lanes > 1 {
        policies.insert(
            1,
            Policy {
                label: "serial-batch",
                batch: config.width * config.batch,
                lanes: 1,
                grouped: false,
            },
        );
        policies.push(Policy {
            label: "parallel",
            batch: config.batch,
            lanes: config.lanes,
            grouped: true,
        });
    }
    if config.scrub.reverse {
        policies.reverse();
    }
    let mut probes = Vec::new();
    for p in policies {
        let (r, label) = if p.grouped {
            (b, "grouped")
        } else {
            (a, config.scrub.policy)
        };
        let inv = &r.inventory;
        let items = model::objects(inv)?;
        let trial = Trial {
            case: s.case,
            id,
            catalog: &s.case.dir.join(label),
            pool: &s.root.join(label),
            inv,
            items: &items,
        };
        probes.push(p.exercise(&trial, &config.scrub, s, r)?);
    }
    let mut result = json!({"files":original,"grouped":grouped,"policies":probes,
        "headroom_percent":20,"qualification":"none"});
    if !config.damage.is_whole() {
        let items = model::objects(&b.inventory)?;
        let paired = Trial {
            case: s.case,
            id,
            catalog: &s.case.dir.join("grouped"),
            pool: &s.root.join("grouped"),
            inv: &b.inventory,
            items: &items,
        };
        let (evidence, writes) = reflink::compare(
            &paired,
            s.page,
            victim,
            &original["damage"],
            &grouped["damage"],
            config.scrub.reverse,
        )?;
        let counts = b
            .extent
            .as_ref()
            .map(|e| e.counts.iter().map(|&n| n as u64).collect::<Vec<_>>())
            .ok_or_else(|| GoalError::Invalid("missing extent geometry".into()))?;
        let charge = |key: &str| {
            b.row[key]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid(format!("missing price {key}")))
        };
        let grouped_cost = &probes
            .iter()
            .find(|p| p["label"] == "extent")
            .ok_or_else(|| GoalError::Invalid("missing grouped arm".into()))?["cost"];
        let plan = planning::plan(&planning::Input {
            ranges: b.inventory.ranges,
            counts,
            group_bytes: share(&items),
            logical: s.sizes.logical(),
            history_bytes: s.budget.values.history_bytes,
            repair_seconds: s.budget.values.repair_seconds,
            shared_bps: s.budget.values.shared_bps,
            link_bps: s.budget.values.link_bps,
            peak_bytes: charge("peak_link_bytes")?,
            observed_shared_bps: charge("required_shared_bps")?,
            observed_link_bps: charge("required_link_bps")?,
            shifted_bps: grouped_cost["rescheduled_shared_bps"].as_u64(),
            writes,
        })?;
        result["reflink"] = evidence;
        result["planning"] = plan;
    }
    Ok(result)
}

pub(super) fn print(value: &Value) {
    println!(
        "Slot files {} → {} · allocated {} → {} B · single-damage write {} → {} B",
        value["files"]["files"],
        value["grouped"]["files"],
        value["files"]["allocated_bytes"],
        value["grouped"]["allocated_bytes"],
        value["files"]["damage"]["written_bytes"],
        value["grouped"]["damage"]["written_bytes"]
    );
    if value.get("reflink").is_some() {
        let w = &value["reflink"]["writes"];
        println!(
            "staged repair {} · {} submitted B vs {} whole B ({}) · readback {} B · 4 KiB {} vs {}",
            w["path"],
            w["staged_bytes"],
            w["whole_bytes"],
            if w["credited"] == true {
                "credited"
            } else {
                "no credit"
            },
            value["reflink"]["whole_file_bytes"],
            w["staged_4k"],
            w["whole_4k"]
        );
        let b = &value["planning"]["budget"];
        println!(
            "planning only · floor {} B/s · observed link {} B/s · provisioned {} / {} B/s · \
             shared {} B/s · directory retained {} → {} B",
            b["link_floor_bps"],
            b["link_observed_bps"],
            b["minimum_provisioned_link_bps"],
            b["minimum_provisioned_shared_bps"],
            b["shared_observed_bps"],
            value["planning"]["directory"]["direct"]["retained_bytes"],
            value["planning"]["directory"]["shared"]["retained_bytes"]
        );
    }
    for p in value["policies"].as_array().expect("extent policies") {
        println!(
            "{} · {} turns · median repair {} µs · modeled lanes at 80% {}",
            p["label"], p["turns"], p["median_scrub_us"], p["cost"]["observed_mean_lanes"]
        );
    }
}
