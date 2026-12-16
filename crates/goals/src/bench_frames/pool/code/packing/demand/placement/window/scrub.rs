//! Measure paired losses and return on the same physical layout as independent repair.
use super::*;
use crate::bench_frames::pool::code::recovery::Member;
mod inspect;
pub(super) mod live_scrub;
mod mixed;
mod schedule_cost;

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
    "failure-at-s",
    "return-after-s",
    "checked-ranges",
];

#[derive(Clone, Serialize)]
pub(super) struct Config {
    pub policy: &'static str,
    pub reverse: bool,
    pub interval_ms: u64,
    #[serde(skip)]
    pub workers: Option<extents::Policy>,
    failure_at_s: u64,
    return_after_s: u64,
    checked: usize,
}

impl Config {
    pub fn load(cli: &Cli, budget: &limits::Budget, n: usize) -> Result<Self> {
        let policy = cli.flags.get("policy").map_or("window", String::as_str);
        let policy = POLICIES.into_iter().find(|&p| p == policy).ok_or_else(|| {
            GoalError::Invalid("expected --policy balanced, online or window".into())
        })?;
        let interval_ms = number(cli, "scrub-ms", 2)? as u64;
        let checked = number(cli, "checked-ranges", 0)?;
        let failure_at_s = number(cli, "failure-at-s", 0)? as u64;
        let return_after_s =
            number(cli, "return-after-s", budget.values.repair_seconds as usize)? as u64;
        ensure(
            (1..=25).contains(&interval_ms),
            "benchmark --scrub-ms must be 1..=25",
        )?;
        ensure(
            failure_at_s < budget.values.audit_seconds
                && checked < n
                && (checked == 0 || failure_at_s != 0),
            "failure must fall in the audit window with a nonempty unpaid suffix and time for prior checks",
        )?;
        ensure(
            failure_at_s.checked_add(return_after_s).is_some()
                && failure_at_s
                    .checked_add(budget.values.repair_seconds)
                    .is_some(),
            "scrub schedule overflow",
        )?;
        Ok(Self {
            workers: None,
            policy,
            reverse: cli.flags.get("order").is_some_and(|v| v == "reverse"),
            interval_ms,
            checked,
            failure_at_s,
            return_after_s,
        })
    }
}

/// Immediately after the separate group repair, check all four assigned shards.
pub(super) fn control(t: &Trial<'_>, page: usize, group: usize, held: usize) -> Result<Value> {
    let mut after = 0;
    let mut commands = Vec::new();
    let start = Instant::now();
    let mut first = 0;
    for last in inventory::extents::boundaries(t.inv, page)? {
        let chunk = &t.items[first..last];
        let mut members = [Member::default(); 8];
        for item in chunk {
            for s in roles(item) {
                members[s].checked += 1;
                members[s].read_bytes += item.bytes.div_ceil(2);
            }
        }
        let end = chunk.last().expect("nonempty").end;
        let r = t.case.cli(
            "repair-code",
            &[
                t.catalog,
                Path::new("--tier-code"),
                t.pool,
                Path::new("--ranges"),
                Path::new(&page.to_string()),
                Path::new("--after"),
                Path::new(&after.to_string()),
            ],
        )?;
        ensure(
            r == json!({"store_id":t.id,"head":t.case.plan.total_commits(),"external_through":t.inv.transactions,
            "external_ranges":t.inv.ranges,"external_bytes":t.inv.object_bytes,"after":after,"through":end,
            "next":(end<t.inv.transactions).then_some(end),"group":null,"withhold":null,
            "scanned_ranges":chunk.len(),"shard_bytes":share(chunk),"source_read_bytes":0,
            "pair_checks":chunk.len(),"pair_rejections":0,"members":members}),
            "separate scrub did not check the complete assigned set",
        )?;
        commands.push(r);
        after = end;
        first = last;
    }
    let elapsed = micros(start);
    measure::unchanged(t)?;
    Ok(json!({"group":group,"withhold":held,"elapsed_us":elapsed,"pages":commands}))
}

#[derive(Clone, Copy)]
pub(super) struct Outage {
    pub group: usize,
    pub held: usize,
}

pub(super) fn compare(
    config: &Config,
    study: &Study<'_>,
    id: StoreId,
    run: &Observation,
) -> Result<Value> {
    ensure(
        run.separate_scrubs.len() == 12 && run.repairs.len() == 12,
        "incomplete separate controls",
    )?;
    let items = model::objects(&run.inventory)?;
    let trial = Trial {
        case: study.case,
        id,
        catalog: &study.case.dir.join(config.policy),
        pool: &study.root.join(config.policy),
        inv: &run.inventory,
        items: &items,
    };
    let mut order = (0..4)
        .flat_map(|g| {
            (0..4)
                .filter(move |&w| w != g)
                .map(move |w| Outage { group: g, held: w })
        })
        .collect::<Vec<_>>();
    if config.reverse {
        order.reverse();
    }
    let mut observations = Vec::new();
    let mut affected = 0;
    for loss in order {
        let sample = live_scrub::observe(&trial, study.history, loss, config, run.schedule.marker)?;
        affected += usize::from(sample["observed_progress"] == true);
        observations.push(sample);
    }
    let bytes = share(&items);
    let restart = live_scrub::restart(&trial, config, run.schedule.marker)?;
    let prices = schedule_cost::compare(config, study, run, &items)?;
    let cadence = schedule_cost::cadence(config, study, &observations)?;
    Ok(
        json!({"outages":observations,"progress_during_mixed":affected,"scenarios":12,"interrupted":restart,
        "group_bytes":bytes,"separate_body_bytes":8*bytes,"combined_body_bytes":6*bytes,
        "saved_read_bytes":2*bytes,"cost":prices,"cadence":cadence}),
    )
}

pub(super) fn print(result: &Value) {
    let bill = &result["cost"];
    println!(
        "Paired repair + scrub: {} → {} B per failure · observed mixed progress {}/12",
        result["separate_body_bytes"],
        result["combined_body_bytes"],
        result["progress_during_mixed"]
    );
    println!(
        "Projected shared B/s: {} separate · {} combined · rescheduled bandwidth fit separate {} / combined {}",
        bill["separate_bps"],
        bill["combined_bps"],
        bill["rescheduled_separate"]["fits"],
        bill["rescheduled_combined"]["fits"]
    );
    println!(
        "Repair timer alone requires at least {} lane(s) at the modeled size",
        result["cadence"]["repair"]["timer_lower_bound_lanes"]
    );
}
