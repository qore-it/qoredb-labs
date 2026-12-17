//! Fixed generated inputs. Keep the two live voters and every closed cut identical.
use crate::{Result, encode, mkdir, ns, save, sha};
use qoredb::{
    handoff::branches::Select,
    quorum::{Answer, Config, Head, Leader, Mode, Preparation, Read, Transaction},
};
use qoredb_goals::order::{self, Arm, Case, Report, Sample};
use qoredb_reference::{backup, checked, local::Local, view};
use serde_json::{Value, json};
use std::{fs, path::Path, thread, time::Instant};

mod net;
use net::Link;
type Service<'a> = Leader<&'a Link>;

fn build(l: &Service<'_>, case: Case) -> Result<Vec<Transaction>> {
    let mut txs = Vec::new();
    for i in 0u8..8 {
        let mut t = checked(l.begin(0, 0, 100 + u64::from(i)))?;
        if case.race {
            match i {
                0 => {
                    if !checked(l.range(&mut t, 40, 42, Select::Latest))?
                        .items
                        .is_empty()
                    {
                        return Err("expected empty predicate".into());
                    }
                }
                1 => {
                    checked(t.insert(41, 10, &order::payload(i, 41, case.bytes)))?;
                    txs.push(t);
                    continue;
                }
                2 | 3 => {
                    let selector = if i == 2 {
                        Select::Latest
                    } else {
                        Select::Effective(1)
                    };
                    if checked(l.point(&mut t, if i == 2 { 42 } else { 41 }, selector))?
                        .document
                        .is_some()
                    {
                        return Err("nonempty initial read".into());
                    }
                    if i == 2 {
                        txs.push(t);
                        continue;
                    }
                }
                _ => {}
            }
        }
        for key in [2 * i, 2 * i + 1, 128 + 2 * i, 129 + 2 * i] {
            checked(t.put(key, 10, &order::payload(i, key, case.bytes)))?;
        }
        txs.push(t);
    }
    Ok(txs)
}

fn cuts(l: &Service<'_>) -> Result<Vec<String>> {
    let mut output = Vec::new();
    for slot in 0..=l.head().slot {
        let pin = view(l, 0, 0, Some(slot))?;
        let Answer::Feed(feed) = checked(l.read(0, Read::Feed(pin.clone(), None, 16)))? else {
            return Err("missing feed".into());
        };
        if feed.view != pin || feed.next.is_some() {
            return Err("incomplete cut".into());
        }
        output.push(sha(&encode(&feed.items)?));
    }
    Ok(output)
}

fn measure(root: &Path, index: usize, seed: &backup::Seal, case: Case) -> Result<Sample> {
    let dir = root.join(format!("cell-{index:03}"));
    backup::restore(&root.join("seed"), seed, &dir)?;
    let link = Link::open(&dir, seed.config, case.arm.carry())?;
    let mut leader = checked(Leader::elect(seed.config, 2, &link))?;
    if leader.head() != &seed.head {
        return Err("different initial head".into());
    }
    let txs = build(&leader, case)?;
    let mut rival = checked(leader.begin(0, 0, 500))?;
    checked(rival.put(41, 2, "intervening"))?;
    let baseline = link.baseline()?;
    link.take()?;
    let clock = link.clock;
    let start_ns = ns(clock);
    let deposits = if case.arm.staged() {
        let (first, second) = thread::scope(|s| {
            let first = s.spawn(|| checked(leader.stage_intents(&txs[..4])));
            let second = checked(leader.stage_intents(&txs[4..]))?;
            Ok::<_, String>((first.join().map_err(|_| "deposit worker failed")??, second))
        })?;
        Some((first, second))
    } else {
        None
    };
    let deposited_ns = if deposits.is_some() {
        ns(clock)
    } else {
        start_ns
    };
    let ordering_ns = if case.race {
        let decision = checked(leader.certify(Mode::Ordered, &[rival]))?;
        if decision.outcomes[0].receipt.sequence != 1 || decision.outcomes[0].receipt.events != 1 {
            return Err("rival did not win the first position".into());
        }
        link.drain()?;
        ns(clock)
    } else {
        deposited_ns
    };
    let ready = if case.arm == Arm::Log {
        Some(checked(leader.prepare_ordered(Preparation::Log, &txs))?)
    } else {
        None
    };
    let selecting_ns = if ready.is_some() {
        ns(clock)
    } else {
        ordering_ns
    };
    let batch = if let Some((a, b)) = deposits {
        checked(leader.order_intents(&[&a, &b]))?
    } else if let Some(p) = ready {
        checked(leader.decide_prepared(p))?
    } else {
        checked(leader.certify_window(&txs))?
    };
    let ack_ns = ns(clock);
    let header = leader.head().clone();
    let mut voters = link.at_ack(case.arm.carry(), &baseline, &header)?;
    link.drain()?;
    let drained_ns = ns(clock);
    link.finish(&mut voters, &baseline, &header)?;
    let raw = encode(&link.take()?)?;
    save(&root.join(format!("wire-{index:03}.json")), &raw)?;
    let live = cuts(&leader)?;
    drop(leader);
    drop(link);
    let start = Instant::now();
    let link = Link::open(&dir, seed.config, false)?;
    let mut fresh = checked(Leader::elect(seed.config, 3, &link))?;
    let reopen_ns = ns(start);
    let mut retried = Vec::new();
    for group in txs.chunks(4) {
        let answer = checked(fresh.certify(Mode::Ordered, group))?;
        if answer.reused != [true; 4] {
            return Err("retry allocated new positions".into());
        }
        retried.extend(answer.outcomes);
    }
    let recovered_cuts = cuts(&fresh)?;
    if header != *fresh.head()
        || live != recovered_cuts
        || batch.reused != [false; 8]
        || batch.outcomes != retried
    {
        return Err("ordered answers changed on reopen".into());
    }
    Ok(Sample {
        case,
        wire_sha256: sha(&raw),
        start_ns,
        deposited_ns,
        ordering_ns,
        selecting_ns,
        ack_ns,
        drained_ns,
        reopen_ns,
        voters,
        outcomes: json!(batch.outcomes),
        retried: json!(retried),
        head: header.digest,
        reopened_head: fresh.head().digest.clone(),
        cuts: live,
        recovered_cuts,
    })
}

pub fn run(root: &Path) -> Result<Value> {
    mkdir(root)?;
    let genesis = root.join("genesis");
    let db = Local::create(&genesis, [10, 20, 30])?;
    let config = db.config();
    let head = db.head().clone();
    drop(db);
    let seed = backup::capture(&genesis, config, &head, &root.join("seed"))?;
    let binary = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    let samples = order::schedule()
        .into_iter()
        .enumerate()
        .map(|(i, c)| measure(root, i, &seed, c))
        .collect::<Result<Vec<_>>>()?;
    let report = Report {
        schema: order::SCHEMA.into(),
        profile: order::PROFILE.into(),
        qualification: "none".into(),
        binary_sha256: sha(&binary),
        domain: config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&report)?;
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":order::SCHEMA,"sha256":sha(&raw),"samples":report.samples.len(),"qualification":"none"}),
    )
}
