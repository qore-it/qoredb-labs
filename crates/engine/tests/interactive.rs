//! Bounded interactive certification, real replicas, and logical serial replay.
#[path = "interactive/clients.rs"]
mod clients;
#[path = "interactive/fixture.rs"]
mod fixture;
#[path = "branches/oracle.rs"]
mod oracle;

use clients::Client;
use fixture::{Service, Subject, Traffic};
use oracle::Oracle;
use qoredb::handoff::branches::{Action, Edit, Error, Query, Request, Rule, Select, View, Write};
use qoredb::handoff::owner::digest;
use qoredb::quorum::*;
use serde::Serialize;
use std::thread;
use std::time::Instant;

fn us(t: Instant) -> u64 {
    t.elapsed().as_micros().try_into().unwrap()
}
fn view(l: &Service, branch: u32) -> View {
    let Answer::View(v) = l.read(branch, Read::View(branch, None)).unwrap() else {
        panic!("missing view")
    };
    v
}
fn put(key: u8, text: &str) -> Write {
    Write {
        key,
        time: 10,
        edit: Edit::Put(text.into()),
    }
}

struct History {
    model: Oracle,
    preimages: Vec<String>,
    head: Head,
}

impl History {
    fn append(&mut self, c: &Command) {
        let raw = serde_json::to_string(&(&self.head, c)).unwrap();
        self.head.slot += 1;
        if matches!(c.request.action, Action::Policy(_)) {
            self.head.policy = self.head.slot;
        }
        self.head.digest = digest(&raw);
        self.preimages.push(raw);
    }
    fn submit(&mut self, l: &mut Service, id: u64, action: Action) {
        let cmd = Command {
            actor: 0,
            request: Request {
                id,
                base: view(l, 0),
                action,
            },
        };
        let r = l.commit(&cmd).unwrap();
        self.append(&cmd);
        assert_eq!(l.head(), &self.head);
        self.model.accept(r.sequence, &cmd.request);
    }
    fn seed(l: &mut Service, cold: u64) -> Self {
        let mut h = Self {
            model: Oracle::new(),
            preimages: vec![],
            head: l.head().clone(),
        };
        for id in 1..=cold {
            h.submit(l, id, Action::Update(vec![put(200, "cold")]))
        }
        h.submit(
            l,
            51,
            Action::Update(vec![
                put(1, "2"),
                put(2, "red"),
                put(3, "on"),
                put(4, "on"),
                put(5, "original"),
                put(7, "restricted"),
            ]),
        );
        h.submit(l, 52, Action::Fork { child: 1, owner: 1 });
        h
    }
    fn verify(&mut self, l: &Service, commands: Vec<Command>, clients: &[Client], batch: &Batch) {
        assert_eq!(commands.len(), clients.len());
        assert_eq!(batch.outcomes.len(), clients.len());
        for ((c, command), d) in clients.iter().zip(commands).zip(&batch.outcomes) {
            assert_eq!(command.actor, c.ticket.view().branch);
            assert_eq!(command.request.id, c.ticket.id());
            assert_eq!(command.request.base, *c.ticket.view());
            let verdict = c.decide(&self.model, self.head.policy);
            assert_eq!(
                d.verdict,
                verdict,
                "independent decision for {}",
                c.ticket.id()
            );
            assert_eq!(d.receipt.store_id, c.ticket.view().cut.domain);
            assert_eq!(d.receipt.sequence, self.head.slot + 1);
            self.append(&command);
            if verdict == Verdict::Committed {
                assert_eq!(d.receipt.events as usize, c.writes.len());
                let req = Request {
                    id: c.ticket.id(),
                    base: c.current(&self.model, self.head.policy),
                    action: Action::Update(c.writes.clone()),
                };
                self.model.accept(self.head.slot, &req);
            } else {
                assert_eq!(d.receipt.events, 0);
                self.model.advance(self.head.slot);
            }
        }
        assert_eq!(l.head(), &self.head);
    }
}

#[derive(Serialize)]
struct Cohort {
    clients: Vec<Client>,
    before: Head,
    after: Head,
    submitted: u64,
    finished: u64,
    traffic: Traffic,
    batch: Batch,
}

fn concurrent(
    l: &Service,
    h: &History,
    ids: std::ops::RangeInclusive<u64>,
    clock: Instant,
) -> Vec<Client> {
    thread::scope(|scope| {
        ids.map(|id| scope.spawn(move || clients::execute(l, &h.model, id, clock)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|j| j.join().unwrap())
            .collect()
    })
}

fn tickets(clients: &[Client]) -> Vec<Transaction> {
    clients.iter().map(|c| c.ticket.clone()).collect()
}

fn close(
    s: &mut Subject,
    h: &mut History,
    clients: Vec<Client>,
    mode: Mode,
    clock: Instant,
) -> Cohort {
    let before = h.head.clone();
    let requests = tickets(&clients);
    s.take_traffic();
    let submitted = us(clock);
    let batch = s
        .leader
        .certify(mode, &requests)
        .unwrap_or_else(|e| panic!("close of {}: {e:?}", requests[0].id()));
    let finished = us(clock);
    let traffic = s.take_traffic();
    assert!(batch.reused.iter().all(|b| !b));
    h.verify(&s.leader, s.proposal(&before), &clients, &batch);
    Cohort {
        clients,
        before,
        after: h.head.clone(),
        submitted,
        finished,
        traffic,
        batch,
    }
}

fn retry(s: &mut Subject, mode: Mode, groups: &[Cohort]) -> Vec<Batch> {
    let head = s.leader.head().clone();
    let mut retries = vec![];
    for g in groups.iter().rev() {
        let mut requests = tickets(&g.clients);
        requests.reverse();
        let results = s.leader.certify(mode, &requests).unwrap();
        assert!(results.outcomes.iter().rev().eq(&g.batch.outcomes));
        assert_eq!(results.reused, vec![true; requests.len()]);
        assert_eq!(s.leader.head(), &head);
        retries.push(results);
    }
    retries
}

#[derive(Serialize, Default)]
struct Checks {
    points: usize,
    pages: usize,
    feed_pages: usize,
    ids: Vec<Vec<u64>>,
}

fn audit(l: &Service, m: &Oracle) -> Checks {
    let mut checks = Checks::default();
    for b in 0..=1 {
        let v = view(l, b);
        assert_eq!(v.cut.through, m.through());
        for k in [
            1, 2, 3, 4, 5, 7, 10, 11, 21, 22, 30, 31, 32, 33, 41, 42, 43, 140, 145, 146,
        ] {
            for select in [Select::Latest, Select::Effective(15), Select::Effective(20)] {
                let Answer::Point(p) = l.read(b, Read::Point(v.clone(), k, select)).unwrap() else {
                    panic!("point")
                };
                assert_eq!(p.view, v);
                assert_eq!(p.document, m.point(&v, k, select));
                checks.points += 1;
            }
        }
        for text in [None, Some("red".into())] {
            let q = Query {
                start: 1,
                end: 200,
                text,
                select: Select::Latest,
            };
            let mut all = vec![];
            let mut cursor = None;
            loop {
                let Answer::Hits(p) = l
                    .read(b, Read::Page(v.clone(), q.clone(), cursor, 4))
                    .unwrap()
                else {
                    panic!("page")
                };
                assert_eq!(p.view, v);
                checks.pages += 1;
                assert!(checks.pages < 64);
                all.extend(p.items);
                cursor = p.next;
                if cursor.is_none() {
                    break;
                }
            }
            assert_eq!(all, m.page(&v, &q));
        }
        let mut feed = vec![];
        let mut cursor = None;
        loop {
            let Answer::Feed(p) = l.read(b, Read::Feed(v.clone(), cursor, 4)).unwrap() else {
                panic!("feed")
            };
            assert_eq!(p.view, v);
            checks.feed_pages += 1;
            assert!(checks.feed_pages < 64);
            feed.extend(p.items);
            cursor = p.next;
            if cursor.is_none() {
                break;
            }
        }
        assert_eq!(feed, m.feed(&v));
        checks.ids.push(feed.iter().map(|d| d.request).collect());
    }
    checks
}

fn run(mode: Mode, cold: u64, boundary: Boundary) {
    let mut s = Subject::new();
    let mut h = History::seed(&mut s.leader, cold);
    let clock = Instant::now();
    let initial = s.snapshots([0, 1, 2]);
    let mut cohorts = vec![];
    let old = view(&s.leader, 0);
    let first = concurrent(&s.leader, &h, 101..=104, clock);
    cohorts.push(close(&mut s, &mut h, first, mode, clock));
    let coarse = s
        .leader
        .commit(&Command {
            actor: 0,
            request: Request {
                id: 900,
                base: old.clone(),
                action: Action::Update(vec![put(12, "unrelated")]),
            },
        })
        .unwrap_err();
    assert_eq!(coarse, Failure::Rejected(Error::Conflict));
    for id in [105, 109, 113] {
        let clients = concurrent(&s.leader, &h, id..=id + 3, clock);
        cohorts.push(close(&mut s, &mut h, clients, mode, clock));
    }
    let old_transaction = clients::execute(&s.leader, &h.model, 117, clock);
    h.submit(&mut s.leader, 53, Action::Policy(Rule::Erase(7)));
    let stale = s
        .leader
        .read(0, Read::Point(old, 7, Select::Latest))
        .unwrap_err();
    assert_eq!(stale, Failure::Rejected(Error::Stale));
    let mut group = vec![old_transaction];
    group.extend(concurrent(&s.leader, &h, 118..=120, clock));
    cohorts.push(close(&mut s, &mut h, group, mode, clock));
    let before = h.head.clone();
    let clients = concurrent(&s.leader, &h, 121..=124, clock);
    let requests = tickets(&clients);
    let submitted = us(clock);
    let (traffic, recovery) = s.interrupt(boundary, mode, &requests);
    let batch = s.leader.certify(mode, &requests).unwrap();
    let finished = us(clock);
    assert_eq!(batch.reused, [true; 4]);
    h.verify(&s.leader, s.proposal(&before), &clients, &batch);
    cohorts.push(Cohort {
        clients,
        before,
        after: h.head.clone(),
        submitted,
        finished,
        traffic,
        batch,
    });
    let mut wrong = requests[1].clone();
    wrong.put(150, 100, "change").unwrap();
    let mismatch = s.leader.certify(mode, &[wrong]).unwrap_err();
    assert_eq!(mismatch, Failure::Rejected(Error::Mismatch));
    let survivors = audit(&s.leader, &h.model);
    let switch = s.replace();
    let retried = retry(&mut s, mode, &cohorts);
    for id in 125..=127 {
        let client = clients::execute(&s.leader, &h.model, id, clock);
        cohorts.push(close(&mut s, &mut h, vec![client], mode, clock));
    }
    let post = audit(&s.leader, &h.model);
    let final_pair = s.snapshots([0, 2]);
    let max_close = cohorts
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 5)
        .map(|(_, g)| g.finished - g.submitted)
        .max()
        .unwrap();
    let pass =
        max_close <= 250_000 && recovery.elapsed_us <= 2_000_000 && switch.elapsed_us <= 2_000_000;
    println!(
        "interactive-case {}",
        serde_json::json!({
            "mode":mode,"cold":cold,"boundary":boundary,"config":s.config,
            "initial":initial,"cohorts":cohorts,"preimages":h.preimages,
            "refusals":[coarse,stale,mismatch],"recovery":recovery,"survivors":survivors,
            "switch":switch,"retried":retried,"post":post,"final_pair":final_pair,
            "max_close":max_close,"pass":pass,"wall_us":us(clock),
        })
    );
}

fn main() {
    let mut modes = [Mode::Serial, Mode::Ordered, Mode::Parallel];
    for cold in [0, 8] {
        for phase in [Boundary::Accepted, Boundary::Applied] {
            for mode in modes {
                run(mode, cold, phase)
            }
            modes.rotate_left(1);
        }
    }
    println!("interactive-complete: 12 cases");
}
