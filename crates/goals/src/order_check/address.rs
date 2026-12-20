//! Compare physically checked ballots with selected edit extents and local read responses.
use super::*;
use order::{address as data, lifecycle as life, wave::Shape};
use qoredb_goals::{canonical::digest_of, convergence::address as plan};
use std::{collections::BTreeSet, os::unix::fs::MetadataExt};

mod clocks;
mod fields;
use clocks::Window;
pub(super) use fields::charged;

pub(super) const INPUTS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "causal",
    "out",
];
pub(super) const FLAGS: &[&str] = &[
    "plan",
    "prices",
    "upstream",
    "owner",
    "layout",
    "lifecycle",
    "native",
    "causal",
    "bin",
    "work",
    "sha256",
    "inventory-sha256",
    "stores",
    "out",
];

fn load(root: &Path, r: &data::Report) -> Result<(life::Report, Vec<data::Extra>)> {
    let mut samples = vec![];
    let mut extra = vec![];
    let mut seen = BTreeSet::new();
    for (i, pin) in r.samples.iter().enumerate() {
        let wave = root.join(format!("wave-{i:03}.json")).symlink_metadata()?;
        require(
            wave.is_file() && wave.nlink() == 1 && seen.insert((wave.dev(), wave.ino())),
            "aliased address trace",
        )?;
        let path = root.join(format!("sample-{i:03}.json"));
        let m = path.symlink_metadata()?;
        require(
            m.nlink() == 1 && seen.insert((m.dev(), m.ino())),
            "aliased address sample",
        )?;
        let bytes = pinned(&path, pin, 256 << 10)?;
        let s: data::Sample = serde_json::from_slice(&bytes)?;
        require(
            serde_json::to_vec(&s)? == bytes,
            "noncanonical address sample",
        )?;
        samples.push(s.history);
        extra.push(s.extra);
    }
    Ok((
        life::Report {
            schema: r.schema.clone(),
            plan_sha256: r.plan_sha256.clone(),
            binary_sha256: r.binary_sha256.clone(),
            qualification: r.qualification.clone(),
            domain: r.domain,
            genesis_sha256: r.genesis_sha256.clone(),
            samples,
        },
        extra,
    ))
}

fn summary(rows: &[lifecycle::Row], extra: &[data::Extra], costs: &[[Window; 3]]) -> Result<Value> {
    let mut fits = 0;
    let mut tier = 0;
    let mut calls = 0;
    let mut rounds = 0;
    let mut jobs = 0;
    let mut fields = 0;
    let mut paired = vec![];
    for ((r, x), windows) in rows.iter().zip(extra).zip(costs) {
        if let Some(tables) = &x.tables {
            fields += tables.iter().flatten().map(Vec::len).sum::<usize>();
        }
        for (base, w) in r.base.windows.iter().zip(windows) {
            require(
                base.local_view_ns == w.view.total
                    && base.observe_ns == w.point.total
                    && base.follow_ns == w.follow.total
                    && w.ledger_ns <= base.ack_ns,
                "read or vote clocks disagree",
            )?;
            tier += usize::from(w.tier);
            fits += usize::from(base.complete_ns <= base.budget_ns);
            calls += w.view.calls + w.point.calls + w.follow.calls;
            rounds += base.rounds;
            jobs += base.jobs;
        }
    }
    for arm in [data::Arm::Typed, data::Arm::View, data::Arm::Index] {
        let mut wins = [0; 6];
        let mut pairs = 0;
        let mut fewer = 0;
        for (i, treatments) in extra.as_chunks::<4>().0.iter().enumerate() {
            let id = |a| {
                treatments
                    .iter()
                    .position(|x| x.arm == a)
                    .map(|k| 4 * i + k)
                    .ok_or_else(|| bad("missing control"))
            };
            let control = id(arm)?;
            let target = id(data::Arm::Fields)?;
            for g in 1..3 {
                let stats = |j: usize| {
                    let w = costs[j][g];
                    let b = rows[j].base.windows[g];
                    [
                        w.follow.execute + w.point.execute,
                        w.follow.encode + w.point.encode,
                        w.follow.total + w.point.total,
                        b.ack_ns,
                        b.through_read_ns,
                        b.complete_ns,
                    ]
                };
                let fetched = |j: usize| costs[j][g].point_bytes + costs[j][g].follow_bytes;
                fewer += usize::from(fetched(target) < fetched(control));
                for (win, (after, before)) in wins
                    .iter_mut()
                    .zip(stats(target).into_iter().zip(stats(control)))
                {
                    *win += usize::from(after < before);
                }
                pairs += 1;
            }
        }
        require(pairs == 24, "lost later windows")?;
        paired.push(json!({"control":arm,"pairs":pairs,"fields_faster":wins,
            "fields_fewer_indexed_bytes":if arm==data::Arm::Index{Some(fewer)}else{None}}));
    }
    require(
        calls == 864 && rounds == 1104 && jobs == 3024 && fields == 2112,
        "address coverage changed",
    )?;
    Ok(
        json!({"histories":48,"windows":144,"local_reads":calls,"rounds":rounds,
        "attempts":jobs,"closed_prefixes":48*25,"reopened_values":48*48,
        "selected_fields":fields,"reopened_probes":48*6,"tier_fits":tier,
        "complete_fits":fits,"later_pairs":paired,
        "phases":["data_execute","data_encode","data_total","ack","through_read","complete"]}),
    )
}

fn inspect(root: &Path, stores: &Path, r: &data::Report) -> Result<(Value, Value, Vec<Value>)> {
    let (history, extra) = load(root, r)?;
    let schedule = data::schedule();
    let cases = schedule
        .iter()
        .map(|(_, case)| (data::OBSERVER, *case))
        .collect::<Vec<_>>();
    let guarded = fields::expected(r.domain, Shape::Guarded)?;
    let reply = fields::expected(r.domain, Shape::Reply)?;
    let mut costs = vec![];
    let (rows, physical) = lifecycle::replay(root, stores, &history, &cases, |i, _, trace| {
        let s = &history.samples[i];
        let x = &extra[i];
        require(x.arm == schedule[i].0, "changed address treatment")?;
        clocks::matched(x, &extra[i - i % 4])?;
        let expected = if s.base.case.shape == Shape::Reply {
            &reply
        } else {
            &guarded
        };
        if x.arm == data::Arm::Fields {
            require(
                x.tables
                    .as_ref()
                    .is_some_and(|ts| ts.iter().all(|t| t == expected)),
                "field address or digest differs from selected history",
            )?;
        } else {
            require(x.tables.is_none(), "unexpected field overlay")?;
        }
        costs.push(clocks::check(s, x, trace)?);
        Ok(())
    })?;
    require(
        physical["votes"] == 288
            && physical["seals"] == 288
            && physical["history_stores"] == 768
            && physical["history_frames"] == 4848,
        "lost physical address evidence",
    )?;
    let summary = summary(&rows, &extra, &costs)?;
    let samples = rows
        .iter()
        .zip(extra)
        .zip(costs)
        .map(|((r, x), w)| json!({"arm":x.arm,"history":r,"clocks":w}))
        .collect();
    Ok((summary, physical, samples))
}

pub(super) fn run(cli: &Cli, root: &Path, raw: &[u8], pin: &str) -> Result<ExitCode> {
    let inventory = required(cli, "inventory-sha256")?;
    require(is_sha256(inventory), "invalid address inventory pin")?;
    let report: data::Report = serde_json::from_slice(raw)?;
    require(
        report.schema == data::SCHEMA
            && report.qualification == "none"
            && report.plan_sha256 == sha256_hex(plan::PLAN)
            && is_sha256(&report.genesis_sha256)
            && report.samples.len() == 48
            && serde_json::to_vec(&report)? == raw,
        "invalid address manifest",
    )?;
    pinned(
        Path::new(required(cli, "bin")?),
        &report.binary_sha256,
        256 << 20,
    )?;
    let stores = cli.flags.get("stores").map_or(root, Path::new);
    let (summary, physical, samples) = inspect(root, stores, &report)?;
    require(
        physical["inventory_sha256"] == inventory,
        "closed address store inventory differs from pin",
    )?;
    let space = progress::address_space(cli)?;
    require(
        space["summary"]["admitted"] == true,
        "unfunded address trial",
    )?;
    progress::emit(
        cli,
        &json!({"schema":"qoredb-goals/verify-address/v3","verified":true,
        "inventory_sha256":inventory,
        "report_sha256":pin,"plan_sha256":report.plan_sha256,"binary_sha256":report.binary_sha256,
        "domain":report.domain,"genesis_sha256":report.genesis_sha256,"space_sha256":digest_of(&space)?,
        "causal_receipt_sha256":space["causal_receipt_sha256"],"model":space["summary"],
        "summary":summary,"physical":physical,"samples":samples,"hardware_verified":false,
        "qualification_evidence":false,"deployment_authorized":false,"representative":false,
        "limits":["Local generated clocks include transport and evidence. No remote or power-loss measurement.",
        "The two live voters keep the Complete projection. Rotation is a separate recovery test.",
        "The proposed single-store price does not describe the measured vote or install."]}),
    )
}
