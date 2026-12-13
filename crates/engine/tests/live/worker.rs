use super::cluster::Cluster;
use super::transport::{Worker, rpc, serve, socket};
use super::{Arm, Cell, bytes, us};
use qoredb::quorum::live::{Base, Capacity, Learner, MAX_PIECE, Piece, Window};
use qoredb::quorum::{Config, Failure, Head, Snapshot};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::path::Path;
use std::time::Instant;

const CAPACITY: Capacity = Capacity {
    available_bytes: MAX_PIECE as u64 * 2,
    incoming_bytes: MAX_PIECE as u64,
    installs: 2,
    arrivals: 1,
};

impl Cluster {
    pub fn pin(&self, base: Base) -> Window {
        let (a, b) = (self.member(1), self.member(2));
        Window::pin(
            [a.as_ref().unwrap(), b.as_ref().unwrap()],
            base,
            0,
            CAPACITY,
        )
        .unwrap()
    }

    pub fn congested(&self, base: Base) -> Failure {
        let (a, b) = (self.member(1), self.member(2));
        let cap = Capacity {
            incoming_bytes: CAPACITY.available_bytes,
            ..CAPACITY
        };
        Window::pin([a.as_ref().unwrap(), b.as_ref().unwrap()], base, 0, cap).unwrap_err()
    }

    pub fn piece(&self, cut: &Window, slot: u64, image: bool) -> Piece {
        self.member(1)
            .as_mut()
            .unwrap()
            .export(cut, slot, image)
            .unwrap()
    }
}

#[derive(Serialize, Deserialize)]
pub enum Task {
    Begin(Window),
    Copy(Vec<Input>),
}

#[derive(Serialize, Deserialize)]
pub struct Input {
    slot: u64,
    image: bool,
    piece: Option<Piece>,
}

#[derive(Serialize, Deserialize)]
pub struct Applied {
    pub head: Head,
    pub cached: bool,
    pub image: bool,
    pub bytes: u64,
    pub install_us: u64,
    pub blocks: u64,
    pub built_bytes: u64,
}

#[derive(Serialize, Deserialize)]
pub struct Report {
    pub base: Base,
    pub snap: Snapshot,
    pub applied: Vec<Applied>,
}

fn save(root: &Path, name: &str, v: &impl Serialize) -> u64 {
    let path = root.join(name);
    let data = serde_json::to_vec(v).unwrap();
    fs::write(&path, &data).unwrap();
    File::open(&path).unwrap().sync_all().unwrap();
    File::open(root).unwrap().sync_all().unwrap();
    data.len() as u64
}

pub fn child(root: &Path) {
    let config = serde_json::from_slice(&fs::read(root.join("config")).unwrap()).unwrap();
    let mut target = Learner::open(&root.join("learner"), config).unwrap();
    serve(&socket(root, "copy"), |task: Task| {
        let mut applied = vec![];
        match task {
            Task::Begin(w) => target.begin(&w).unwrap(),
            Task::Copy(batch) => {
                assert!((1..=2).contains(&batch.len()));
                for i in batch {
                    let start = Instant::now();
                    let cached = i.piece.is_none();
                    let piece = i.piece.unwrap_or_else(|| {
                        let path = root.join(format!("unit-{}", i.slot));
                        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
                    });
                    let size = piece.bytes().unwrap() as u64;
                    let head = target.install(&piece, i.image).unwrap();
                    assert_eq!(head.slot, i.slot);
                    let work = target.take_index_work();
                    applied.push(Applied {
                        head,
                        cached,
                        image: i.image,
                        bytes: size,
                        install_us: us(start),
                        blocks: work.blocks,
                        built_bytes: work.block_bytes,
                    });
                }
            }
        }
        Report {
            base: target.base().unwrap(),
            snap: target.snapshot().unwrap(),
            applied,
        }
    })
}

pub fn prepare(root: &Path, c: &Cluster, cell: Cell) -> (Window, Setup) {
    save(root, "config", &c.config);
    let target = Learner::open(&root.join("learner"), c.config).unwrap();
    let base = target.base().unwrap();
    let congested = c.congested(base.clone());
    assert_eq!(congested, qoredb::quorum::Failure::Limit);
    let w = c.pin(base);
    let mut cache_bytes = 0;
    if cell.sparse {
        for offset in [1, 3, 5, 7] {
            let n = cell.cold + offset;
            cache_bytes += save(root, &format!("unit-{n}"), &c.piece(&w, n, true));
        }
    }
    let before = target.snapshot().unwrap();
    assert_eq!(before.head.slot, cell.cold);
    (
        w,
        Setup {
            before,
            cache_bytes,
            congested,
        },
    )
}

#[derive(Serialize)]
pub struct Setup {
    pub before: Snapshot,
    pub cache_bytes: u64,
    pub congested: qoredb::quorum::Failure,
}

pub fn protect(root: &Path, c: &Cluster, cold: u64) -> u64 {
    if cold == 0 {
        return 0;
    }
    let mut t = Learner::open(&root.join("learner"), c.config).unwrap();
    let w = c.pin(t.base().unwrap());
    t.begin(&w).unwrap();
    let mut total = bytes(&w);
    for i in 1..=cold {
        let p = c.piece(&w, i, false);
        total += p.bytes().unwrap() as u64;
        t.install(&p, false).unwrap();
    }
    assert_eq!(&t.base().unwrap().head, w.through());
    total
}

pub fn batch(c: &Cluster, cell: Cell, w: &Window, from: u64, to: u64) -> Task {
    let mut v = vec![];
    for offset in from + 1..=to {
        let slot = cell.cold + offset;
        let hit = cell.sparse && [1, 3, 5, 7].contains(&offset);
        let image = offset <= 7 && (cell.arm == Arm::Snapshot || (cell.arm == Arm::Units && hit));
        let piece = (!hit).then(|| c.piece(w, slot, image));
        v.push(Input { slot, image, piece });
    }
    Task::Copy(v)
}

pub struct Copy<'a> {
    root: &'a Path,
    task: Worker,
}

impl<'a> Copy<'a> {
    pub fn start(root: &'a Path) -> Self {
        Self {
            root,
            task: Worker::start(root, "copy"),
        }
    }

    pub fn run(&self, t: &Task) -> Report {
        rpc(&socket(self.root, "copy"), t).unwrap()
    }

    pub fn stop(mut self) {
        self.task.kill()
    }

    pub fn reopen(self, config: Config) -> Learner {
        let path = self.root.join("learner");
        self.stop();
        Learner::open(&path, config).unwrap()
    }
}
