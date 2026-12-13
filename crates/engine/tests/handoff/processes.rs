use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qoredb::handoff::owner::{Call, Owner, Response};
use qoredb::handoff::{Boundary, Fault, Group, Intent, Node, Pin, Publisher, Row, Transport, Work};
use serde::{Deserialize, Serialize};

use super::transport::{self, Worker, socket};
use super::{Config, since};

#[derive(Serialize, Deserialize)]
pub(super) enum Command {
    Startup,
    Footprint,
    Pin,
    Get(Pin, u8, Option<i64>),
    Replay(u64),
    ForeignMap(u64),
    Submit(Pin, Vec<Intent>),
    Copy,
    Switch,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) enum Reply {
    Info(qoredb::StoreInfo),
    Head(Pin),
    Row(Option<Row>),
    Group(Group),
    Done,
}

#[derive(Serialize, Deserialize)]
struct Request {
    stop: Option<Boundary>,
    command: Command,
}

#[derive(Serialize, Deserialize)]
struct Returned {
    result: Result<Reply, Fault>,
    work: Work,
    service_us: u64,
}

#[derive(Serialize, Deserialize)]
struct Marker {
    phase: Boundary,
    work: Work,
    service_us: u64,
}

type Stop = Arc<Mutex<(Option<Boundary>, Instant)>>;

struct Local {
    root: PathBuf,
    stop: Stop,
    fault: Arc<Mutex<MapTest>>,
}

#[derive(Default)]
struct MapTest {
    capture: bool,
    foreign: Option<String>,
}

impl Transport for Local {
    fn exchange(&self, node: Node, command: Call) -> Response {
        let role = match node {
            Node::A => "a",
            Node::B => "b",
        };
        let text = transport::rpc::<_, Response>(&socket(&self.root, role), &command)
            .unwrap_or(Err(qoredb::handoff::owner::Refusal::Unavailable))?;
        if matches!(command, Call::Get { .. }) {
            let mut fault = self.fault.lock().unwrap();
            if fault.capture {
                fault.foreign = Some(text.clone());
            } else if let Some(foreign) = fault.foreign.take() {
                assert_eq!(text.len(), foreign.len());
                assert_ne!(text, foreign);
                return Ok(foreign);
            }
        }
        Ok(text)
    }

    fn boundary(&self, phase: Boundary, work: &Work) {
        let (stop, begin) = *self.stop.lock().unwrap();
        if stop != Some(phase) {
            return;
        }
        let marker = Marker {
            phase,
            work: *work,
            service_us: since(begin),
        };
        UnixDatagram::unbound()
            .unwrap()
            .send_to(
                &serde_json::to_vec(&marker).unwrap(),
                self.root.join("barrier"),
            )
            .unwrap();
        loop {
            std::thread::park();
        }
    }
}

pub(super) fn child(root: &Path, role: &str) {
    assert!(matches!(role, "a" | "b" | "p"));
    let db = root.join(format!("{role}.store"));
    let endpoint = socket(root, role);
    if role != "p" {
        let mut owner = if db.exists() {
            Owner::open(&db).unwrap()
        } else {
            Owner::create(&db).unwrap()
        };
        transport::serve(&endpoint, move |call: Call| owner.handle(call));
        return;
    }
    let now = Instant::now();
    let stop = Arc::new(Mutex::new((None, now)));
    let fault = Arc::new(Mutex::new(MapTest::default()));
    let routing = Local {
        root: root.into(),
        stop: stop.clone(),
        fault: fault.clone(),
    };
    let mut publisher = if db.exists() {
        Publisher::recover(&db, routing).unwrap()
    } else {
        let config: Config =
            serde_json::from_slice(&fs::read(root.join("config.json")).unwrap()).unwrap();
        Publisher::create(&db, config.design, config.idle, routing).unwrap()
    };
    let startup = since(now);
    transport::serve(&endpoint, move |query: Request| {
        let begin = Instant::now();
        *stop.lock().unwrap() = (query.stop, begin);
        let boot = matches!(query.command, Command::Startup);
        let result = match query.command {
            Command::Footprint => publisher.catalog_info().map(Reply::Info),
            Command::Pin | Command::Startup => Ok(Reply::Head(publisher.pin())),
            Command::Get(pin, key, at) => publisher.read(&pin, key, at).map(Reply::Row),
            Command::Replay(g) => publisher.group(g).map(Reply::Group),
            Command::ForeignMap(g) => {
                fault.lock().unwrap().capture = true;
                publisher.group(g - 1).unwrap();
                fault.lock().unwrap().capture = false;
                publisher.group(g).map(Reply::Group)
            }
            Command::Submit(pin, items) => publisher
                .publish(pin.domain, pin.epoch, items)
                .map(Reply::Group),
            Command::Copy => publisher.start_move().map(|()| Reply::Done),
            Command::Switch => publisher
                .advance_move()
                .and_then(|done| done.then_some(Reply::Done).ok_or(Fault::Limit)),
        };
        Returned {
            result,
            work: publisher.take_work(),
            service_us: if boot { startup } else { since(begin) },
        }
    });
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct Span {
    pub tag: String,
    pub start_us: u64,
    pub end_us: u64,
    pub service_us: u64,
    pub work: Work,
    pub outcome: String,
}

#[derive(Clone)]
pub(super) struct Client {
    pub origin: Instant,
    endpoint: PathBuf,
    spans: Arc<Mutex<Vec<Span>>>,
}

impl Client {
    pub fn log(&self) -> Vec<Span> {
        self.spans.lock().unwrap().clone()
    }

    pub fn send(&self, tag: &str, command: Command) -> Result<Reply, Fault> {
        let start_us = since(self.origin);
        let response: Returned = transport::rpc(
            &self.endpoint,
            &Request {
                command,
                stop: None,
            },
        )
        .unwrap();
        let outcome = response
            .result
            .as_ref()
            .map_or_else(|e| format!("{e:?}"), |_| "ok".into());
        let span = Span {
            tag: tag.into(),
            start_us,
            end_us: since(self.origin),
            service_us: response.service_us,
            work: response.work,
            outcome,
        };
        self.spans.lock().unwrap().push(span);
        response.result
    }

    pub fn pin(&self) -> Pin {
        let Reply::Head(pin) = self.send("pin", Command::Pin).unwrap() else {
            panic!("missing pin")
        };
        pin
    }

    pub fn read(&self, pin: &Pin, key: u8, at: Option<i64>) -> Option<Row> {
        let Reply::Row(row) = self
            .send("read", Command::Get(pin.clone(), key, at))
            .unwrap()
        else {
            panic!("missing row reply")
        };
        row
    }

    pub fn replay(&self, group: u64) -> Group {
        let Reply::Group(g) = self.send("replay", Command::Replay(group)).unwrap() else {
            panic!("missing replay")
        };
        g
    }

    pub fn submit(&self, tag: &str, token: &Pin, items: &[Intent]) -> Group {
        let Reply::Group(g) = self
            .send(tag, Command::Submit(token.clone(), items.to_vec()))
            .unwrap()
        else {
            panic!("missing group")
        };
        g
    }
}

pub(super) struct Cluster {
    root: PathBuf,
    a: Worker,
    b: Worker,
    p: Worker,
    barrier: UnixDatagram,
    pub client: Client,
}

impl Cluster {
    pub fn footprint(&self) -> [qoredb::StoreInfo; 3] {
        let response: Returned = transport::rpc(
            &self.client.endpoint,
            &Request {
                command: Command::Footprint,
                stop: None,
            },
        )
        .unwrap();
        let Reply::Info(catalog) = response.result.unwrap() else {
            panic!("missing catalog counters")
        };
        let info = |role| {
            let serialized: Response =
                transport::rpc(&socket(&self.root, role), &Call::Info).unwrap();
            serde_json::from_str(&serialized.unwrap()).unwrap()
        };
        [catalog, info("a"), info("b")]
    }

    pub fn launch(root: &Path, config: Config, origin: Instant) -> Self {
        fs::write(
            root.join("config.json"),
            serde_json::to_vec(&config).unwrap(),
        )
        .unwrap();
        let barrier = UnixDatagram::bind(root.join("barrier")).unwrap();
        barrier
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let client = Client {
            origin,
            endpoint: socket(root, "p"),
            spans: Arc::default(),
        };
        let cluster = Self {
            root: root.into(),
            a: Worker::start(root, "a"),
            b: Worker::start(root, "b"),
            p: Worker::start(root, "p"),
            barrier,
            client,
        };
        cluster.client.send("create", Command::Startup).unwrap();
        cluster
    }

    pub fn log(&self) -> Vec<Span> {
        self.client.log()
    }
    pub fn stop_b(&mut self) {
        self.b.kill()
    }
    pub fn restart_b(&mut self) {
        let start = since(self.client.origin);
        self.b = Worker::start(&self.root, "b");
        self.record_start("restart_b", start)
    }
    pub fn return_a(&mut self) -> Response {
        let start = since(self.client.origin);
        self.a = Worker::start(&self.root, "a");
        self.record_start("restart_a", start);
        let start_us = since(self.client.origin);
        let reply: Response = transport::rpc(
            &socket(&self.root, "a"),
            &Call::Put {
                epoch: 1,
                objects: vec!["delayed".into()],
            },
        )
        .unwrap();
        self.client.spans.lock().unwrap().push(Span {
            tag: "old_owner".into(),
            start_us,
            end_us: since(self.client.origin),
            service_us: 0,
            work: Work::default(),
            outcome: reply
                .as_ref()
                .map_or_else(|e| format!("{e:?}"), |_| "ok".into()),
        });
        reply
    }
    fn record_start(&self, tag: &str, start_us: u64) {
        self.client.spans.lock().unwrap().push(Span {
            tag: tag.into(),
            start_us,
            end_us: since(self.client.origin),
            service_us: 0,
            work: Work::default(),
            outcome: "ok".into(),
        });
    }

    pub fn interrupt(&mut self, command: Command, phase: Boundary) -> Pin {
        let start_us = since(self.client.origin);
        let endpoint = self.client.endpoint.clone();
        let pending = std::thread::spawn(move || {
            transport::rpc::<_, Returned>(
                &endpoint,
                &Request {
                    command,
                    stop: Some(phase),
                },
            )
        });
        let mut bytes = [0; 4096];
        let n = self.barrier.recv(&mut bytes).unwrap();
        let marker: Marker = serde_json::from_slice(&bytes[..n]).unwrap();
        assert_eq!(marker.phase, phase);
        self.p.kill();
        assert!(
            pending.join().unwrap().is_err(),
            "a reply escaped before the kill"
        );
        self.client.spans.lock().unwrap().push(Span {
            tag: format!("kill_{phase:?}"),
            start_us,
            end_us: since(self.client.origin),
            service_us: marker.service_us,
            work: marker.work,
            outcome: "unknown".into(),
        });
        if phase == Boundary::Fenced {
            self.a.kill();
        }
        let start = since(self.client.origin);
        self.p = Worker::start(&self.root, "p");
        let Reply::Head(pin) = self.client.send("recover", Command::Startup).unwrap() else {
            panic!("no head")
        };
        self.record_start("restart_p", start);
        pin
    }
}
