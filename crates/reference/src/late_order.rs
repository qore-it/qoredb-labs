//! Fixed generated inputs. Keep the two live voters and every closed cut identical.
use crate::{Result, encode, mkdir, ns, save, sha};
use qoredb::{
    handoff::branches::{Cursor, Select, View},
    quorum::{
        Answer, Config, CutMode, Head, Leader, Mode, Preparation, Read, Recheck, Transaction,
        WindowMode,
    },
};
use qoredb_goals::order::{self, Arm, Case, Report, Sample, Study};
use qoredb_reference::{backup, checked, local::Local, view};
use serde_json::{Value, json};
use std::{fs, path::Path, thread, time::Instant};

pub(crate) mod net;
use net::Link;
type Service<'a> = Leader<&'a Link>;

fn writes(t: &mut Transaction, i: u8, bytes: usize) -> Result<()> {
    for key in [2 * i, 2 * i + 1, 128 + 2 * i, 129 + 2 * i] {
        checked(t.put(key, 10, &order::payload(i, key, bytes)))?;
    }
    Ok(())
}

fn build(l: &Service<'_>, case: Case, voting: bool) -> Result<Vec<Transaction>> {
    let mut txs = Vec::new();
    for i in 0u8..8 {
        let mut t = checked(l.begin(0, 0, 100 + u64::from(i)))?;
        if case.wide {
            let at = if i < 4 {
                Select::Latest
            } else {
                Select::Effective(1)
            };
            if !checked(l.range(&mut t, 40, 56, at))?.items.is_empty() {
                return Err("nonempty guarded range".into());
            }
        } else if case.race {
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
                    if i == 2 || voting {
                        txs.push(t);
                        continue;
                    }
                }
                _ => {}
            }
        }
        writes(&mut t, i, case.bytes)?;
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

struct Lagging {
    upper: View,
    cursor: Cursor,
    pages: Vec<String>,
}

impl Lagging {
    fn hold(l: &Service<'_>, prior: View) -> Result<Self> {
        let upper = view(l, 0, 0, None)?;
        let Answer::Feed(page) = checked(l.read(0, Read::Follow(prior, upper.clone(), 2)))? else {
            return Err("no follow page".into());
        };
        if page.view != upper {
            return Err("follow cut changed".into());
        }
        Ok(Self {
            upper,
            cursor: page.next.ok_or("missing pending cursor")?,
            pages: vec![sha(&encode(&page.items)?)],
        })
    }
    fn resume(mut self, l: &Service<'_>) -> Result<Vec<String>> {
        for _ in 1..self.upper.cut.through.div_ceil(2) {
            let Answer::Feed(page) =
                checked(l.read(0, Read::Feed(self.upper.clone(), Some(self.cursor), 2)))?
            else {
                return Err("no resumed page".into());
            };
            if page.view != self.upper {
                return Err("resumed at another cut".into());
            }
            self.pages.push(sha(&encode(&page.items)?));
            let Some(next) = page.next else {
                if self.pages.len() as u64 != self.upper.cut.through.div_ceil(2) {
                    return Err("early feed end".into());
                }
                return Ok(self.pages);
            };
            self.cursor = next;
        }
        Err("unbounded feed continuation".into())
    }
}

fn measure(
    root: &Path,
    index: usize,
    seed: &backup::Seal,
    case: Case,
    study: Study,
) -> Result<Sample> {
    let dir = root.join(format!("cell-{index:03}"));
    backup::restore(&root.join("seed"), seed, &dir)?;
    let link = Link::open(&dir, seed.config, case.arm.carry(), study)?;
    let mut leader = checked(Leader::elect(seed.config, 2, &link))?;
    if leader.head() != &seed.head {
        return Err("different initial head".into());
    }
    let mut txs = build(&leader, case, study == Study::Vote)?;
    let subscriber = if study != Study::Late {
        let before = view(&leader, 0, 0, None)?;
        let Answer::Feed(page) = checked(leader.read(0, Read::Feed(before.clone(), None, 2)))?
        else {
            return Err("missing empty subscription".into());
        };
        if page.view != before || !page.items.is_empty() || page.next.is_some() {
            return Err("subscriber did not start at genesis".into());
        }
        Some(before)
    } else {
        None
    };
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
    let mut held = None;
    let mut frames = [[0; 3]; 2];
    let deposited_ns = if case.arm.precheck() {
        if case.arm.linked() {
            let mode = match case.arm {
                Arm::Inline => CutMode::Inline,
                Arm::InlineSeal => CutMode::InlineSeal,
                Arm::Reference => CutMode::Reference,
                Arm::ReferenceSeal => CutMode::ReferenceSeal,
                _ => return Err("unknown cut".into()),
            };
            held = Some(checked(leader.prepare_cut(mode, &txs))?);
        } else {
            checked(leader.precheck_window(&txs))?;
        }
        if leader.head() != &seed.head {
            return Err("precheck reserved a decision".into());
        }
        link.measure_frames(&baseline, &mut frames, 0)?;
        ns(clock)
    } else if deposits.is_some() {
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
        link.measure_frames(&baseline, &mut frames, 1)?;
        if study == Study::Vote {
            let last = checked(leader.point(&mut txs[3], 42, Select::Latest))?;
            if last.document.is_some() {
                return Err("late interaction moved its base".into());
            }
            writes(&mut txs[3], 3, case.bytes)?;
        }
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
    let batch = if let Some(cut) = held {
        checked(leader.publish_cut(cut))?
    } else if case.arm.recheck() {
        let mode = match case.arm {
            Arm::Full => Recheck::Full,
            Arm::Probe => Recheck::Probe,
            Arm::Delta => Recheck::Delta,
            _ => return Err("unknown recheck".into()),
        };
        checked(leader.certify_prechecked(mode, &txs))?
    } else if study != Study::Late {
        let mode = match case.arm {
            Arm::Carry => WindowMode::Direct,
            Arm::Ballot => WindowMode::Ballot,
            Arm::DirectDraft => WindowMode::DirectDraft,
            Arm::BallotDraft => WindowMode::BallotDraft,
            _ => return Err("not a vote arm".into()),
        };
        checked(leader.certify_window_with(mode, &txs))?
    } else if let Some((a, b)) = deposits {
        checked(leader.order_intents(&[&a, &b]))?
    } else if let Some(p) = ready {
        checked(leader.decide_prepared(p))?
    } else {
        checked(leader.certify_window(&txs))?
    };
    let ack_ns = ns(clock);
    let header = leader.head().clone();
    let mut voters = link.at_ack(case.arm.carry(), &baseline, &header)?;
    if study == Study::Cut {
        link.measure_frames(&baseline, &mut frames, 2)?;
        for (v, growth) in voters.iter_mut().zip(frames) {
            v.frame_growth = Some(growth);
        }
    }
    link.drain()?;
    let drained_ns = ns(clock);
    link.finish(&mut voters, &baseline, &header)?;
    let raw = encode(&link.take()?)?;
    save(&root.join(format!("wire-{index:03}.json")), &raw)?;
    let live = cuts(&leader)?;
    let pending = subscriber
        .map(|old| Lagging::hold(&leader, old))
        .transpose()?;
    drop(leader);
    drop(link);
    let start = Instant::now();
    let link = Link::open(&dir, seed.config, false, Study::Late)?;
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
    let lagging_pages = pending.map(|held| held.resume(&fresh)).transpose()?;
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
        lagging_pages,
    })
}

pub fn run(root: &Path, study: Study) -> Result<Value> {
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
    let (schema, cases, _) = study.plan();
    let samples = cases
        .into_iter()
        .enumerate()
        .map(|(i, c)| measure(root, i, &seed, c, study))
        .collect::<Result<Vec<_>>>()?;
    let report = Report {
        schema: schema.into(),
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
        json!({"schema":schema,"sha256":sha(&raw),"samples":report.samples.len(),"qualification":"none"}),
    )
}
