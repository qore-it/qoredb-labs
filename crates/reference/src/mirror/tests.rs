//! Meaningful end-to-end checks over a real three-voter local quorum.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use qoredb::RuleCompression;
use qoredb::handoff::branches::{Action, Document, Edit, Hit, Query, Request, Select, View, Write};
use qoredb::quorum::{
    Answer, Command, Config, Design, Leader, Network, Packet, Read, Replica, Response, bootstrap,
};

use super::Mirror;

#[derive(Clone)]
struct Net {
    peers: Arc<[Mutex<Replica>; 3]>,
}

impl Network for Net {
    fn send(&self, id: u8, packet: &Packet) -> Option<Response> {
        Some(
            self.peers[id as usize]
                .lock()
                .unwrap()
                .handle(packet.clone()),
        )
    }
}

struct Cluster {
    _dir: tempfile::TempDir,
    base: PathBuf,
    cfg: Config,
}

impl Cluster {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("voters");
        let cfg = bootstrap(&base, Design::Complete, [0, 1, 2]).unwrap();
        Self {
            _dir: dir,
            base,
            cfg,
        }
    }

    fn leader(&self, term: u64) -> Leader<Net> {
        let net = Net {
            peers: Arc::new(std::array::from_fn(|i| {
                Mutex::new(
                    Replica::open(&self.base.join(i.to_string()), self.cfg, i as u8).unwrap(),
                )
            })),
        };
        Leader::elect(self.cfg, term, net).unwrap()
    }
}

fn view(leader: &Leader<Net>, branch: u32, actor: u32) -> View {
    match leader.read(actor, Read::View(branch, None)).unwrap() {
        Answer::View(view) => view,
        answer => panic!("unexpected view answer: {answer:?}"),
    }
}

fn commit(
    leader: &mut Leader<Net>,
    actor: u32,
    base: View,
    action: Action,
    id: u64,
) -> qoredb::Receipt {
    leader
        .commit(&Command {
            actor,
            request: Request { id, base, action },
        })
        .unwrap()
}

fn update(writes: Vec<(u8, i64, Edit)>) -> Action {
    Action::Update(
        writes
            .into_iter()
            .map(|(key, time, edit)| Write { key, time, edit })
            .collect(),
    )
}

fn put(key: u8, time: i64, text: &str) -> (u8, i64, Edit) {
    (key, time, Edit::Put(text.into()))
}

fn native_point(
    leader: &Leader<Net>,
    actor: u32,
    view: &View,
    key: u8,
    select: Select,
) -> Option<Document> {
    match leader
        .read(actor, Read::Point(view.clone(), key, select))
        .unwrap()
    {
        Answer::Point(point) => point.document,
        answer => panic!("unexpected point answer: {answer:?}"),
    }
}

fn native_hits(leader: &Leader<Net>, actor: u32, view: &View, query: &Query) -> Vec<Hit> {
    match leader
        .read(actor, Read::Page(view.clone(), query.clone(), None, 64))
        .unwrap()
    {
        Answer::Hits(page) => page.items,
        answer => panic!("unexpected page answer: {answer:?}"),
    }
}

fn compare_point(
    mirror: &Mirror,
    leader: &Leader<Net>,
    actor: u32,
    view: &View,
    key: u8,
    select: Select,
) {
    let ours = mirror.point(leader, actor, view, key, select).unwrap();
    assert_eq!(ours.view, *view);
    assert_eq!(ours.key, key);
    assert_eq!(ours.select, select);
    assert_eq!(
        ours.document,
        native_point(leader, actor, view, key, select),
        "point {key} {select:?} at source {}",
        view.cut.through
    );
}

fn compare_hits(mirror: &Mirror, leader: &Leader<Net>, actor: u32, view: &View, query: &Query) {
    let ours = mirror.hits(leader, actor, view, query).unwrap();
    let native = native_hits(leader, actor, view, query);
    assert_eq!(
        ours, native,
        "page {query:?} at source {}",
        view.cut.through
    );
}

fn query(select: Select, start: u8, end: u8, text: Option<&str>) -> Query {
    Query {
        select,
        start,
        end,
        text: text.map(str::to_owned),
    }
}

fn create(dir: &Path, leader: &Leader<Net>, actor: u32, target: &View, format: u8) -> Mirror {
    Mirror::create(dir, leader, actor, target, format, &RuleCompression).unwrap()
}

#[test]
fn a_mirror_can_move_to_a_builder_thread() {
    fn send<T: Send>() {}
    send::<Mirror>();
}

#[path = "test_advance.rs"]
mod advance;
#[path = "test_layout.rs"]
mod layout;
#[path = "test_points.rs"]
mod points;
#[path = "test_recovery.rs"]
mod recovery;
#[path = "test_redaction.rs"]
mod redaction;
