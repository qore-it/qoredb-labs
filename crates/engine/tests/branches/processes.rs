use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::micros;
use super::transport::{Worker, rpc, serve, socket};
use qoredb::handoff::branches::*;
use qoredb::handoff::owner::{Call as OwnerCall, Owner, Refusal, Response};
use qoredb::handoff::{Boundary, Node, Pin, Transport, Work};
use qoredb::{Receipt, StoreInfo};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(super) enum Call {
    Info,
    View(u32, u32, Option<Pin>),
    Commit(u32, Request),
    Page(u32, View, Query, Option<Cursor>, usize),
    Point(u32, View, u8, Select),
    Feed(u32, View, Option<Cursor>, usize),
    Follow(u32, View, View, usize),
    Invalidate(u32),
    Rebuild(u32),
    Start,
    Finish,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) enum Reply {
    Info(StoreInfo),
    View(View),
    Receipt(Receipt),
    Hits(Page<Hit>),
    Feed(Page<Delivery>),
    Point(Point),
    Done,
}

#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Measured {
    pub result: Result<Reply, Error>,
    pub publisher: Work,
    pub index: IndexWork,
    pub service_us: u64,
}

struct Local {
    root: PathBuf,
    boundary: Arc<Mutex<Option<Boundary>>>,
}

impl Transport for Local {
    fn exchange(&self, node: Node, request: OwnerCall) -> Response {
        let role = match node {
            Node::A => "a",
            Node::B => "b",
        };
        rpc(&socket(&self.root, role), &request).unwrap_or(Err(Refusal::Unavailable))
    }
    fn boundary(&self, phase: Boundary, _: &Work) {
        if *self.boundary.lock().unwrap() == Some(phase) {
            UnixDatagram::unbound()
                .unwrap()
                .send_to(
                    &serde_json::to_vec(&phase).unwrap(),
                    self.root.join("barrier"),
                )
                .unwrap();
            loop {
                std::thread::park();
            }
        }
    }
}

fn dispatch(store: &mut BranchStore<Local>, call: Call) -> Result<Reply, Error> {
    match call {
        Call::View(a, b, at) => store.view(a, b, at).map(Reply::View),
        Call::Commit(a, r) => store.commit(a, &r).map(Reply::Receipt),
        Call::Info => store.catalog_info().map(Reply::Info),
        Call::Page(a, v, q, c, n) => store.page(a, &v, &q, c.as_ref(), n).map(Reply::Hits),
        Call::Point(a, v, k, s) => store.point(a, &v, k, s).map(Reply::Point),
        Call::Feed(a, v, c, n) => store.feed(a, &v, c.as_ref(), n).map(Reply::Feed),
        Call::Follow(a, v, w, n) => store.follow(a, &v, &w, n).map(Reply::Feed),
        Call::Invalidate(b) => store.invalidate(0, b).map(|()| Reply::Done),
        Call::Rebuild(b) => store.rebuild(0, b).map(|()| Reply::Done),
        Call::Start => store.start_move().map(|()| Reply::Done),
        Call::Finish => store
            .advance_move()
            .and_then(|done| done.then_some(Reply::Done).ok_or(Error::Limit)),
    }
}

pub(super) fn child(root: &Path, role: &str) {
    assert!(matches!(role, "a" | "b" | "p"));
    let path = root.join(role);
    let endpoint = socket(root, role);
    if role != "p" {
        let mut owner = Owner::create(&path).unwrap();
        serve(&endpoint, move |cmd: OwnerCall| owner.handle(cmd));
        return;
    }
    let boundary = Arc::new(Mutex::new(None));
    let transport = Local {
        root: root.into(),
        boundary: boundary.clone(),
    };
    let mut db = if path.exists() {
        let floor = fs::read_to_string(root.join("floor"))
            .unwrap()
            .parse()
            .unwrap();
        BranchStore::recover(&path, transport, floor).unwrap()
    } else {
        let plan = serde_json::from_slice(&fs::read(root.join("plan")).unwrap()).unwrap();
        BranchStore::create(&path, plan, transport).unwrap()
    };
    serve(
        &endpoint,
        move |(stop, command): (Option<Boundary>, Call)| {
            *boundary.lock().unwrap() = stop;
            let t = Instant::now();
            let result = dispatch(&mut db, command);
            let (publisher, index) = db.take_work();
            Measured {
                result,
                publisher,
                index,
                service_us: micros(t),
            }
        },
    );
}

#[derive(Clone)]
pub(super) struct Client(PathBuf);

impl Client {
    pub fn run(&self, call: Call) -> Measured {
        rpc(&self.0, &(None::<Boundary>, call)).unwrap()
    }
    pub fn ok(&self, call: Call) -> Reply {
        self.run(call).result.unwrap()
    }
    pub fn view(&self, b: u32) -> View {
        self.at(b, None)
    }
    pub fn at(&self, b: u32, pin: Option<Pin>) -> View {
        let Reply::View(view) = self.ok(Call::View(b, b, pin)) else {
            panic!()
        };
        assert_eq!(view.branch, b);
        view
    }
    pub fn commit(&self, r: &Request) -> Receipt {
        let Reply::Receipt(got) = self.ok(Call::Commit(r.base.branch, r.clone())) else {
            panic!()
        };
        assert_eq!(got.store_id, r.base.cut.domain);
        got
    }
    pub fn page(&self, v: &View, q: &Query, c: Option<Cursor>, n: usize) -> Page<Hit> {
        let Reply::Hits(page) = self.ok(Call::Page(v.branch, v.clone(), q.clone(), c, n)) else {
            panic!()
        };
        assert_eq!(page.view, *v);
        assert_eq!(page.query.as_ref(), Some(q));
        assert!(page.items.len() <= n);
        page
    }
}

pub(super) struct Cluster {
    pub client: Client,
    p: Worker,
    a: Worker,
    _b: Worker,
    barrier: UnixDatagram,
    root: tempfile::TempDir,
}

impl Cluster {
    pub fn new(plan: Plan) -> Self {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("plan"), serde_json::to_vec(&plan).unwrap()).unwrap();
        let barrier = UnixDatagram::bind(dir.join("barrier")).unwrap();
        barrier
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let a = Worker::start(dir, "a");
        let b = Worker::start(dir, "b");
        let p = Worker::start(dir, "p");
        let client = Client(socket(dir, "p"));
        let boot = client.run(Call::Info);
        assert!(boot.result.is_ok());
        Self {
            client,
            p,
            a,
            _b: b,
            barrier,
            root,
        }
    }

    pub fn stores(&self) -> [StoreInfo; 3] {
        let info = |name| {
            let r: Response = rpc(&socket(self.root.path(), name), &OwnerCall::Info).unwrap();
            serde_json::from_str(&r.unwrap()).unwrap()
        };
        let Reply::Info(p) = self.client.ok(Call::Info) else {
            panic!()
        };
        [p, info("a"), info("b")]
    }

    pub fn restart(&mut self, fault: Option<(Boundary, Call)>, policy_floor: u64) -> Work {
        if let Some((phase, cmd)) = fault {
            let dest = self.client.0.clone();
            let waiting =
                std::thread::spawn(move || rpc::<_, Measured>(&dest, &(Some(phase), cmd)));
            let mut buf = [0; 128];
            let n = self.barrier.recv(&mut buf).unwrap();
            assert_eq!(
                serde_json::from_slice::<Boundary>(&buf[..n]).unwrap(),
                phase
            );
            self.p.kill();
            assert!(waiting.join().unwrap().is_err());
            if phase == Boundary::Fenced {
                self.a.kill();
            }
        } else {
            self.p.kill();
        }
        fs::write(self.root.path().join("floor"), policy_floor.to_string()).unwrap();
        self.p = Worker::start(self.root.path(), "p");
        let recovery = self.client.run(Call::Info);
        assert!(recovery.result.is_ok());
        assert_eq!(recovery.index.rebuild_groups, 0);
        assert!(recovery.publisher.decoded <= 8);
        recovery.publisher
    }
}
