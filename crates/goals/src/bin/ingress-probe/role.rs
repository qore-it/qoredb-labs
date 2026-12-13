//! One immutable hand-off per edge. No cross-lane barrier at a tree level.
use crate::record::{Lane, hex};
use qoredb_goals::ingress::Summary;
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::Instant;

pub const NONE: u64 = u64::MAX;

pub struct LaneRec {
    pub starts: Vec<u64>,
    pub first_ns: u64,
    pub last_ns: u64,
    pub finish_ns: u64,
    pub digest: [u8; 32],
}

#[repr(align(128))]
#[derive(Default)]
struct Edge(OnceLock<(Summary, u64)>);

impl Edge {
    fn wait(&self, abort: &AtomicBool, deadline: Instant) -> Result<Summary, String> {
        let mut n = 0usize;
        loop {
            if let Some((node, _)) = self.0.get() {
                return Ok(*node);
            }
            if abort.load(Ordering::Acquire) || Instant::now() >= deadline {
                return Err("missing ingress edge".into());
            }
            if n < 2048 {
                std::hint::spin_loop();
            } else {
                std::thread::yield_now();
            }
            n += 1;
        }
    }
}

pub struct Role {
    tree: Vec<Vec<Edge>>,
    lanes: Vec<OnceLock<LaneRec>>,
    root: Edge,
    pub ready: AtomicU64,
    pub compare: AtomicU64,
    pub bind: AtomicU64,
}

impl Role {
    pub fn new(k: usize, depth: usize) -> Self {
        Self {
            tree: (0..=depth)
                .map(|d| (0..k >> d).map(|_| Edge::default()).collect())
                .collect(),
            lanes: (0..k).map(|_| OnceLock::new()).collect(),
            root: Edge::default(),
            ready: AtomicU64::new(NONE),
            compare: AtomicU64::new(NONE),
            bind: AtomicU64::new(NONE),
        }
    }
    pub fn set_lane(&self, i: usize, value: LaneRec) -> Result<(), String> {
        self.lanes[i]
            .set(value)
            .map_err(|_| "duplicate lane".into())
    }
    pub fn lane_records(&self) -> Result<Vec<Lane>, String> {
        self.lanes
            .iter()
            .map(|cell| {
                let r = cell.get().ok_or("missing lane")?;
                Ok(Lane {
                    starts: r.starts.clone(),
                    first_ns: r.first_ns,
                    last_ns: r.last_ns,
                    finish_ns: r.finish_ns,
                    digest: hex(&r.digest),
                })
            })
            .collect()
    }
    pub fn levels(&self) -> Vec<u64> {
        self.tree
            .iter()
            .map(|layer| {
                layer
                    .iter()
                    .map(|slot| slot.0.get().map_or(NONE, |x| x.1))
                    .max()
                    .unwrap_or(NONE)
            })
            .collect()
    }
    pub fn reduce(
        &self,
        lane: usize,
        mut summary: Summary,
        origin: Instant,
        abort: &AtomicBool,
        deadline: Instant,
    ) -> Result<(), String> {
        let mut index = lane;
        for layer in &self.tree {
            layer[index]
                .0
                .set((summary, origin.elapsed().as_nanos() as u64))
                .map_err(|_| "duplicate tree node")?;
            if index % 2 == 1 || layer.len() == 1 {
                return Ok(());
            }
            let right = layer[index + 1].wait(abort, deadline)?;
            summary = summary.join(right)?;
            index /= 2;
        }
        Err("incomplete tree".into())
    }
    pub fn reduced(&self) -> Result<Summary, String> {
        self.tree
            .last()
            .and_then(|row| row[0].0.get())
            .map(|r| r.0)
            .ok_or("incomplete local reduction".into())
    }
    pub fn publish(&self, root: Summary, ns: u64, bind: u64) -> Result<(), String> {
        self.bind.store(bind, Ordering::Release);
        self.ready.store(ns, Ordering::Release);
        self.root
            .0
            .set((root, ns))
            .map_err(|_| "duplicate root".into())
    }
    pub fn wait_root(&self, abort: &AtomicBool, deadline: Instant) -> Result<Summary, String> {
        self.root.wait(abort, deadline)
    }
    pub fn root(&self) -> Result<Summary, String> {
        self.root
            .0
            .get()
            .map(|r| r.0)
            .ok_or("missing role root".into())
    }
}
