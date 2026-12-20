//! D065. Keep real application and predecoded, non-voting fan-outs separate.
pub(crate) mod address;
pub(crate) mod causal;
pub(crate) mod delivery;
pub(crate) mod layout;
pub(crate) mod lifecycle;
pub(crate) mod online;
mod tape;
pub(crate) use tape::compare;

use crate::{
    Result, Study, encode, file_order, late_order::net::Link, mkdir, ns, save, sha, wave_order,
    write,
};
use qoredb::quorum::{
    Answer, Boundary, CutMode, Failure, Leader, Network, Packet, Read, Resident, Response,
    Transaction,
};
use qoredb_goals::order::{
    Exchange,
    dispatch::{self, Arm, Case, Report, Sample, Span},
    wave::{self, Shape, Step, WIDTH},
};
use qoredb_reference::{backup, checked, local::Local, view};
use serde_json::{Value, json};
use std::{fs, path::Path, sync::Mutex, thread, time::Instant};

fn cpu() -> u64 {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

struct Meter<N> {
    clock: Instant,
    net: N,
    rounds: Mutex<Vec<Span>>,
    include_creation: bool,
}

type Replies = std::result::Result<Vec<Option<Response>>, Failure>;

// D065 and D066 start the clock at scatter, after the default broadcast has copied packets.
struct AfterCopies<'a, N>(&'a Meter<N>);

impl<N: Network> Network for AfterCopies<'_, N> {
    fn send(&self, member: u8, p: &Packet) -> Option<Response> {
        self.0.net.send(member, p)
    }
    fn scatter(&self, packets: Vec<Packet>) -> Replies {
        self.0.time(packets.len(), || self.0.net.scatter(packets))
    }
}

impl<N: Network> Network for &Meter<N> {
    fn send(&self, member: u8, p: &Packet) -> Option<Response> {
        self.net.send(member, p)
    }
    fn boundary(&self, at: Boundary) {
        self.net.boundary(at);
    }
    fn broadcast(&self, members: &[u8], packet: Packet) -> Replies {
        if self.include_creation {
            self.time(members.len(), || self.net.broadcast(members, packet))
        } else {
            AfterCopies(self).broadcast(members, packet)
        }
    }
}

impl<N> Meter<N> {
    fn time(&self, count: usize, send: impl FnOnce() -> Replies) -> Replies {
        let begin = ns(self.clock);
        let replies = send()?;
        let end = ns(self.clock);
        self.rounds
            .lock()
            .map_err(|_| Failure::Unavailable)?
            .push(Span { begin, end, count });
        Ok(replies)
    }

    fn take(&self) -> Result<Vec<Span>> {
        Ok(std::mem::take(
            &mut *self.rounds.lock().map_err(|_| "round clock")?,
        ))
    }
}

struct History {
    elected: u64,
    cpu_ns: u64,
    rounds: Vec<Span>,
    calls: Vec<Exchange>,
    groups: Vec<Vec<Transaction>>,
    result: wave::Sample,
}

fn execute<N: Network>(
    network: N,
    link: &Link,
    dir: &Path,
    seed: &backup::Seal,
    case: Case,
    include_creation: bool,
) -> Result<History> {
    conduct(
        network,
        link,
        dir,
        seed,
        case,
        Options {
            include_creation,
            ..Default::default()
        },
    )
}

#[derive(Default)]
struct Options<'a> {
    include_creation: bool,
    layout: qoredb::quorum::QuorumLayout,
    observer: Option<&'a mut lifecycle::Observer>,
}

fn conduct<N: Network>(
    network: N,
    link: &Link,
    dir: &Path,
    seed: &backup::Seal,
    case: Case,
    options: Options<'_>,
) -> Result<History> {
    let Options {
        include_creation,
        layout,
        mut observer,
    } = options;
    let clock = link.clock;
    let meter = Meter {
        clock,
        net: network,
        rounds: Mutex::default(),
        include_creation,
    };
    let mut l = checked(Leader::elect_layout(seed.config, 2, &meter, layout))?;
    if l.head() != &seed.head {
        return Err("changed seed".into());
    }
    let elected = ns(clock);
    let mut lower = view(&l, 0, 0, None)?;
    let mut groups = vec![];
    let reply = case.shape == Shape::Reply;
    for i in 0..if reply { 1 } else { 3 } {
        groups.push(wave_order::group(&l, case.shape, i, false)?);
    }
    let node = |i: usize| link.nodes[i].lock().map_err(|_| "voter lock".to_owned());
    let base = [checked(node(0)?.snapshot())?, checked(node(1)?.snapshot())?];
    let mut prior = [base[0].ledger, base[1].ledger];
    link.take()?;
    meter.take()?;
    let start_cpu = cpu();
    let start_ns = ns(clock);
    let mut from = start_ns;
    let mut steps = vec![];
    for g in 0..3 {
        let inputs_ns = if reply && g > 0 {
            groups.push(wave_order::group(&l, case.shape, g, case.pending)?);
            ns(clock)
        } else {
            from
        };
        let offer = checked(l.prepare_cut(CutMode::InlineSeal, &groups[g]))?;
        let release_ns = ns(clock);
        let batch = checked(l.publish_cut(offer))?;
        let ack_ns = ns(clock);
        if batch.reused != [false; WIDTH] || l.head().slot != ((g + 1) * WIDTH) as u64 {
            return Err("wrong cut or retry".into());
        }
        let mark = |i: usize| wave_order::mark(&*node(i)?, i as u8, prior[i], &l);
        let sync = !observer.as_ref().is_some_and(|o| o.arm.passive);
        let observed = if sync {
            Some([mark(0)?, mark(1)?])
        } else {
            None
        };
        let sync_end = (sync && observer.is_some()).then(|| ns(clock));
        let upper = view(&l, 0, 0, None)?;
        let Answer::Feed(page) = checked(l.read(0, Read::Follow(lower, upper.clone(), WIDTH)))?
        else {
            return Err("missing follow".into());
        };
        if page.view != upper || page.next.is_some() {
            return Err("wrong follow".into());
        }
        lower = upper;
        let read_ns = ns(clock);
        let members = if let Some(o) = &mut observer {
            o.verify(link, &l, prior, observed, sync_end)?
        } else {
            observed.ok_or("lost synchronous marks")?
        };
        link.drain()?;
        let flushed_ns = ns(clock);
        if let Some(o) = &mut observer {
            prior = o.paid(link, &l, &base)?;
        } else {
            for (i, p) in prior.iter_mut().enumerate() {
                *p = checked(node(i)?.ledger_frame_bytes())?;
            }
        }
        let delivered = sha(&encode(&page.items)?);
        let tip = l.head().digest.clone();
        let decisions = json!(batch.outcomes);
        let end_ns = ns(clock);
        steps.push(Step {
            inputs_ns,
            launched_ns: release_ns,
            release_ns,
            ack_ns,
            read_ns,
            flushed_ns,
            end_ns,
            tip,
            decisions,
            delivered,
            members,
        });
        from = end_ns;
    }
    let drained_ns = ns(clock);
    let cpu_ns = cpu() - start_cpu;
    let rounds = meter.take()?;
    let calls = link.take()?;
    let total = |i: usize| wave_order::totals(&*node(i)?, i as u8, &base[i], dir, &l);
    let totals = [total(0)?, total(1)?];
    if let Some(probe) = observer.as_mut().and_then(|o| o.probe.as_mut()) {
        probe.read(link, &l, &lower)?;
    }
    let (cuts, views_sha256) = wave_order::cuts(&l)?;
    let live_retries_sha256 = sha(&encode(&wave_order::retry(&mut l, &groups, &steps)?)?);
    let result = wave::Sample {
        case: case.wave(),
        wire_sha256: sha(&encode(&calls)?),
        start_ns,
        steps,
        abandoned_ns: drained_ns,
        drained_ns,
        reopen_ns: 0,
        totals,
        copies: vec![],
        cuts,
        recovered: vec![],
        views_sha256,
        reopened_views_sha256: String::new(),
        live_retries_sha256,
        retry: Value::Null,
        reopened_head: l.head().digest.clone(),
    };
    Ok(History {
        elected,
        cpu_ns,
        rounds,
        calls,
        groups,
        result,
    })
}

pub(crate) fn measure(root: &Path, seed: &backup::Seal, i: usize, case: Case) -> Result<Sample> {
    Ok(capture(root, seed, i, case, None)?.live)
}

fn capture(
    root: &Path,
    seed: &backup::Seal,
    i: usize,
    case: Case,
    delivery_path: Option<delivery::Path>,
) -> Result<qoredb_goals::order::delivery::Sample> {
    Ok(trial(root, seed, i, case, delivery_path, None)?.sample)
}

struct Captured {
    sample: qoredb_goals::order::delivery::Sample,
    voters: Option<online::Voters>,
}

fn trial(
    root: &Path,
    seed: &backup::Seal,
    i: usize,
    case: Case,
    delivery_path: Option<delivery::Path>,
    serving: Option<qoredb::quorum::indexed::Serving>,
) -> Result<Captured> {
    let dir = root.join(format!("history-{i:03}"));
    backup::restore(&root.join("seed"), seed, &dir)?;
    let link = Link::open(&dir, seed.config, true, Study::Cut)?;
    let clock = link.clock;
    let launch_ns = ns(clock);
    if let Some(mode) = serving {
        for node in &link.nodes {
            checked(
                node.lock()
                    .map_err(|_| "online voter lock")?
                    .enable_online_index(mode),
            )?;
        }
    }
    let transport = &link;
    let path = delivery_path.unwrap_or(delivery::Path::Resident);
    let log = delivery::Log::new(transport, path);
    let (ready_ns, live) = match case.arm {
        Arm::Scoped => (
            ns(clock),
            execute(transport, &link, &dir, seed, case, false)?,
        ),
        Arm::Resident => thread::scope(|scope| -> Result<_> {
            let workers = checked(Resident::new(scope, &transport))?;
            if path != delivery::Path::Resident {
                let courier = checked(qoredb::quorum::parcel::Courier::new(
                    workers,
                    log.mode(),
                    &log,
                ))?;
                return Ok((ns(clock), execute(courier, &link, &dir, seed, case, true)?));
            }
            Ok((
                ns(clock),
                execute(workers, &link, &dir, seed, case, delivery_path.is_some())?,
            ))
        })?,
        Arm::Owner => thread::scope(|scope| -> Result<_> {
            let owner = tape::polled(scope, &transport)?;
            Ok((ns(clock), execute(owner, &link, &dir, seed, case, false)?))
        })?,
    };
    let stopped_ns = ns(clock);
    let frames = log.measured(&live.rounds)?;
    let selected = if serving.is_some() {
        let image = file_order::from_trace(seed.config, &live.calls, 3)?;
        let voters = online::compare(&link, &image)?;
        Some((image, voters))
    } else {
        None
    };
    drop(link);
    let History {
        elected: elected_ns,
        cpu_ns,
        rounds,
        calls,
        groups,
        result: mut history,
    } = live;
    drop(reopen(&dir, seed, &mut history, &groups)?);
    let (image, voters) = match selected {
        Some((image, voters)) => (image, Some(voters)),
        None => (file_order::from_trace(seed.config, &calls, 3)?, None),
    };
    let records = std::array::from_fn(|n| sha(&image.records[n]));
    save(&root.join(format!("wave-{i:03}.json")), &encode(&calls)?)?;
    let (replay_begin_ns, replay_ready_ns, replay_end_ns, probes) =
        tape::replay(clock, case.arm, &calls, &rounds)?;
    let live = Sample {
        case,
        history,
        records,
        launch_ns,
        ready_ns,
        elected_ns,
        cpu_ns,
        stopped_ns,
        rounds,
        replay_begin_ns,
        replay_ready_ns,
        replay_end_ns,
        probes,
    };
    Ok(Captured {
        sample: qoredb_goals::order::delivery::Sample { live, path, frames },
        voters,
    })
}

fn reopen(
    dir: &Path,
    seed: &backup::Seal,
    history: &mut wave::Sample,
    groups: &[Vec<Transaction>],
) -> Result<Link> {
    let open = Instant::now();
    let peers = Link::open(dir, seed.config, false, Study::Late)?;
    let mut after = checked(Leader::elect(seed.config, 3, &peers))?;
    history.reopen_ns = ns(open);
    history.retry = wave_order::retry(&mut after, groups, &history.steps)?;
    (history.recovered, history.reopened_views_sha256) = wave_order::cuts(&after)?;
    if after.head().digest != history.reopened_head
        || history.cuts != history.recovered
        || history.views_sha256 != history.reopened_views_sha256
        || history.live_retries_sha256 != sha(&encode(&history.retry)?)
    {
        return Err("reopen changed the selected history".into());
    }
    Ok(peers)
}

#[test]
fn legacy_timing_enters_at_scatter_but_delivery_includes_construction() {
    struct Hooks(Mutex<Vec<&'static str>>);
    impl Network for Hooks {
        fn send(&self, _: u8, _: &Packet) -> Option<Response> {
            unreachable!()
        }
        fn broadcast(&self, members: &[u8], _: Packet) -> Replies {
            self.0.lock().unwrap().push("broadcast");
            assert_eq!(members, &[0, 2]);
            Ok(vec![None, None])
        }
        fn scatter(&self, packets: Vec<Packet>) -> Replies {
            self.0.lock().unwrap().push("scatter");
            assert_eq!(packets.len(), 2);
            assert_eq!(json!(packets[1])["member"], 2);
            Ok(vec![None, None])
        }
    }
    let packet: Packet = serde_json::from_value(json!({
        "config":{"domain":vec![0u8;16],"generation":1,"design":"Complete","placement":[10,20,30]},
        "member":0,"term":2,"call":"Inspect"
    }))
    .unwrap();
    let mut meter = Meter {
        net: Hooks(Mutex::default()),
        include_creation: false,
        clock: Instant::now(),
        rounds: Mutex::default(),
    };
    (&meter).broadcast(&[0, 2], packet.clone()).unwrap();
    meter.include_creation = true;
    (&meter).broadcast(&[0, 2], packet).unwrap();
    assert_eq!(*meter.net.0.lock().unwrap(), ["scatter", "broadcast"]);
    assert_eq!(
        meter
            .take()
            .unwrap()
            .iter()
            .map(|s| s.count)
            .collect::<Vec<_>>(),
        [2, 2]
    );
}

pub fn run(root: &Path) -> Result<Value> {
    if Resident::<&Link>::STACK_BYTES != dispatch::STACK {
        return Err("changed dispatch stack".into());
    }
    mkdir(root)?;
    let genesis = root.join("genesis");
    let db = Local::create(&genesis, [10, 20, 30])?;
    let (config, head) = (db.config(), db.head().clone());
    drop(db);
    let seed = backup::capture(&genesis, config, &head, &root.join("seed"))?;
    let binary = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    let samples = dispatch::schedule()
        .into_iter()
        .enumerate()
        .map(|(i, c)| measure(root, &seed, i, c))
        .collect::<Result<Vec<_>>>()?;
    let report = Report {
        schema: dispatch::SCHEMA.into(),
        qualification: "none".into(),
        plan_sha256: sha(dispatch::PLAN),
        binary_sha256: sha(&binary),
        domain: config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let pin = sha(&encode(&report)?);
    write(&root.join("report.json"), &report)?;
    Ok(
        json!({"schema":report.schema,"samples":report.samples.len(),"sha256":pin,
        "binary_sha256":report.binary_sha256,"plan_sha256":report.plan_sha256,"qualification":"none"}),
    )
}
