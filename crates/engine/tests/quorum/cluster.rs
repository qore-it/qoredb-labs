use super::transport::{Worker, rpc, serve, socket};
use super::{Loss, micros};
use qoredb::{
    Receipt,
    backup::{self, BackupOptions},
    handoff::branches::View,
    quorum::*,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const PEERS: [&str; 3] = ["r0", "r1", "r2"];
const COPY: BackupOptions = BackupOptions {
    max_bytes: 256 * 1024 * 1024,
};

#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize)]
pub(super) struct Traffic {
    calls: u64,
    bytes: u64,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Interrupted {
    pub phase: Boundary,
    pub traffic: Traffic,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    delayed: Vec<Packet>,
}

#[derive(Default)]
struct Window {
    active: u8,
    interrupt: Option<Boundary>,
    calls: Traffic,
    votes: [Option<Packet>; 3],
}

#[derive(Clone)]
struct Link {
    root: PathBuf,
    window: Arc<Mutex<Window>>,
}

#[derive(Serialize, Deserialize)]
enum Message {
    Peer(Box<Packet>),
    Snapshot,
}
#[derive(Serialize, Deserialize)]
enum MessageReply {
    Peer(Response),
    Snapshot(Snapshot),
}

impl Network for Link {
    fn send(&self, id: u8, p: &Packet) -> Option<Response> {
        if self.window.lock().unwrap().active & (1 << id) == 0 {
            return None;
        }
        let msg = Message::Peer(Box::new(p.clone()));
        let reply: MessageReply = rpc(&socket(&self.root, PEERS[id as usize]), &msg).ok()?;
        let mut w = self.window.lock().unwrap();
        w.calls.calls += 1;
        w.calls.bytes += (serde_json::to_vec(&msg).unwrap().len()
            + serde_json::to_vec(&reply).unwrap().len()
            + 8) as u64;
        if p.is_accept() {
            w.votes[id as usize] = Some(p.clone())
        }
        let MessageReply::Peer(answer) = reply else {
            panic!()
        };
        Some(answer)
    }

    fn boundary(&self, phase: Boundary) {
        let w = self.window.lock().unwrap();
        if w.interrupt != Some(phase) {
            return;
        }
        let marker = Interrupted {
            phase,
            traffic: w.calls,
            delayed: w.votes.iter().flatten().cloned().collect(),
        };
        UnixDatagram::unbound()
            .unwrap()
            .send_to(
                &serde_json::to_vec(&marker).unwrap(),
                self.root.join("barrier"),
            )
            .unwrap();
        loop {
            std::thread::park()
        }
    }
}

#[derive(Serialize, Deserialize)]
enum Task {
    Elect(u64),
    Write(Command),
    Read(u32, Read),
}
#[derive(Debug, Serialize, Deserialize)]
enum Outcome {
    Head(Head),
    Receipt(Receipt),
    Answer(Answer),
}

#[derive(Serialize, Deserialize)]
struct Reply {
    result: Result<Outcome, Failure>,
    traffic: Traffic,
}

fn member_path(root: &Path, id: u8, config: Config) -> PathBuf {
    if config.generation > 1 && id == 0 {
        root.join("replacement")
    } else {
        root.join("nodes").join(id.to_string())
    }
}

pub(super) fn child(root: &Path, role: &str) {
    let config: Config = serde_json::from_slice(&fs::read(root.join("config")).unwrap()).unwrap();
    let addr = socket(root, role);
    if let Some(i) = PEERS.iter().position(|x| *x == role) {
        let path = member_path(root, i as u8, config);
        let mut replica = Replica::open(&path, config, i as u8).unwrap();
        serve(&addr, move |message: Message| match message {
            Message::Peer(p) => MessageReply::Peer(replica.handle(*p)),
            Message::Snapshot => MessageReply::Snapshot(replica.snapshot().unwrap()),
        });
        return;
    }
    assert_eq!(role, "p");
    let link = Link {
        root: root.into(),
        window: Arc::default(),
    };
    let mut service: Option<Leader<Link>> = None;
    serve(
        &addr,
        move |(active, interrupt, task): (u8, Option<Boundary>, Task)| {
            *link.window.lock().unwrap() = Window {
                active,
                interrupt,
                ..Window::default()
            };
            let result = match task {
                Task::Elect(term) => {
                    service = None;
                    Leader::elect(config, term, link.clone()).map(|l| {
                        let head = l.head().clone();
                        service = Some(l);
                        Outcome::Head(head)
                    })
                }
                Task::Write(cmd) => service
                    .as_mut()
                    .ok_or(Failure::NoQuorum)
                    .and_then(|l| l.commit(&cmd))
                    .map(Outcome::Receipt),
                Task::Read(a, q) => service
                    .as_ref()
                    .ok_or(Failure::NoQuorum)
                    .and_then(|l| l.read(a, q))
                    .map(Outcome::Answer),
            };
            Reply {
                result,
                traffic: link.window.lock().unwrap().calls,
            }
        },
    );
}

pub(super) struct Cluster {
    voters: [Worker; 3],
    proposer: Worker,
    barrier: UnixDatagram,
    pub config: Config,
    pub mask: u8,
    pub traffic: Traffic,
    pub read_traffic: Traffic,
    tmp: tempfile::TempDir,
}

impl Cluster {
    pub fn new(design: Design) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let config = bootstrap(&dir.join("nodes"), design, [0, 1, 2]).unwrap();
        fs::write(dir.join("config"), serde_json::to_vec(&config).unwrap()).unwrap();
        let barrier = UnixDatagram::bind(dir.join("barrier")).unwrap();
        barrier
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        Self {
            voters: PEERS.map(|s| Worker::start(dir, s)),
            proposer: Worker::start(dir, "p"),
            barrier,
            config,
            mask: 7,
            traffic: Traffic::default(),
            read_traffic: Traffic::default(),
            tmp,
        }
    }

    fn task(&mut self, task: Task) -> Result<Outcome, Failure> {
        let r: Reply = rpc(
            &socket(self.tmp.path(), "p"),
            &(self.mask, None::<Boundary>, task),
        )
        .unwrap();
        self.traffic = r.traffic;
        r.result
    }
    pub fn elect(&mut self, term: u64) -> Result<Head, Failure> {
        let Outcome::Head(head) = self.task(Task::Elect(term))? else {
            panic!()
        };
        Ok(head)
    }
    pub fn read(&mut self, actor: u32, query: Read) -> Result<Answer, Failure> {
        let result = self.task(Task::Read(actor, query));
        self.read_traffic.calls += self.traffic.calls;
        self.read_traffic.bytes += self.traffic.bytes;
        let Outcome::Answer(a) = result? else {
            panic!()
        };
        Ok(a)
    }
    pub fn view(&mut self, branch: u32) -> View {
        let Answer::View(v) = self.read(branch, Read::View(branch, None)).unwrap() else {
            panic!()
        };
        assert_eq!(v.branch, branch);
        v
    }
    pub fn commit(&mut self, cmd: &Command) -> Result<Receipt, Failure> {
        let Outcome::Receipt(r) = self.task(Task::Write(cmd.clone()))? else {
            panic!()
        };
        assert_eq!(r.store_id, self.config.domain);
        Ok(r)
    }
    pub fn snapshot(&self, id: usize) -> Snapshot {
        let endpoint = socket(self.tmp.path(), PEERS[id]);
        let MessageReply::Snapshot(s) = rpc(&endpoint, &Message::Snapshot).unwrap() else {
            panic!()
        };
        assert_eq!(s.member, id as u8);
        s
    }

    pub fn save_projection(&mut self) {
        self.voters[2].kill();
        let root = self.tmp.path();
        let member = member_path(root, 2, self.config);
        drop(Replica::open(&member, self.config, 2).unwrap());
        backup::backup(&member.join("view"), &root.join("old"), COPY).unwrap();
        self.voters[2] = Worker::start(root, "r2");
    }

    pub fn isolate_and_roll_back_view(&mut self) {
        self.voters[2].kill();
        self.mask = 3;
        let root = self.tmp.path();
        let view = member_path(root, 2, self.config).join("view");
        fs::remove_dir_all(&view).unwrap();
        backup::restore(&root.join("old"), &view, COPY).unwrap();
        fs::remove_dir_all(root.join("old")).unwrap();
    }

    pub fn interrupt(&mut self, cmd: Command, phase: Boundary) -> Interrupted {
        let endpoint = socket(self.tmp.path(), "p");
        let mask = self.mask;
        let waiting = std::thread::spawn(move || {
            rpc::<_, Reply>(&endpoint, &(mask, Some(phase), Task::Write(cmd)))
        });
        let mut buf = vec![0; 65536];
        let n = self.barrier.recv(&mut buf).unwrap();
        let marker: Interrupted = serde_json::from_slice(&buf[..n]).unwrap();
        assert_eq!(marker.phase, phase);
        assert_eq!(marker.delayed.len(), 2);
        self.proposer.kill();
        assert!(waiting.join().unwrap().is_err());
        marker
    }

    pub fn lose(&mut self, loss: Loss) -> Failure {
        self.voters[0].kill();
        self.voters[1].kill();
        let member = member_path(self.tmp.path(), 0, self.config);
        let lost = member.join(match loss {
            Loss::Publisher => "ledger",
            Loss::Payload => "data",
        });
        fs::remove_dir_all(&lost).unwrap();
        fs::File::open(&member).unwrap().sync_all().unwrap();
        assert!(!lost.exists());
        Replica::open(&member, self.config, 0)
            .err()
            .expect("lost copy must fail closed")
    }

    pub fn restart_survivors(&mut self) {
        let root = self.tmp.path();
        self.voters[1] = Worker::start(root, "r1");
        self.voters[2] = Worker::start(root, "r2");
        self.proposer = Worker::start(root, "p");
    }

    pub fn delayed(&self, id: usize, marker: &Interrupted) {
        let packet = marker.delayed[id].clone();
        let MessageReply::Peer(reply) = rpc(
            &socket(self.tmp.path(), PEERS[id]),
            &Message::Peer(Box::new(packet)),
        )
        .unwrap() else {
            panic!()
        };
        assert!(reply.fenced());
    }

    pub fn repair(&mut self) -> (Replacement, u64) {
        let start = Instant::now();
        self.proposer.kill();
        self.voters[1].kill();
        self.voters[2].kill();
        let root = self.tmp.path();
        let restored = replace(
            self.config,
            [
                (1, &member_path(root, 1, self.config)),
                (2, &member_path(root, 2, self.config)),
            ],
            0,
            &root.join("replacement"),
            &root.join("images"),
        )
        .unwrap();
        self.config = restored.config;
        fs::write(
            root.join("config"),
            serde_json::to_vec(&self.config).unwrap(),
        )
        .unwrap();
        self.voters[0] = Worker::start(root, "r0");
        self.voters[2] = Worker::start(root, "r2");
        self.proposer = Worker::start(root, "p");
        self.mask = 5;
        assert_eq!(self.elect(1).unwrap(), restored.head);
        (restored, micros(start))
    }
}
