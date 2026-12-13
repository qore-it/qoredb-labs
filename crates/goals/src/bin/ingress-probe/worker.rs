//! Persistent lane workers and one origin-timed, scheduled-streaming round.

use crate::gate::{Gate, wait_until};
use crate::predicates::{bind, central_compare, resident_check};
use crate::record::{
    DEBIT_NS, ISSUER, OWNER_A, OWNER_B, ROLES, Root, Row, depth, piece_bytes, stripe_bytes,
};
use crate::role::{LaneRec, NONE, Role};
use qoredb_goals::ingress::{BODY_BYTES, Leaf, Scope, Summary};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const ARM_WAIT: Duration = Duration::from_secs(10);
pub const ROUND_WAIT: Duration = Duration::from_secs(20);
const ROLE_WAIT: Duration = Duration::from_secs(10);
const DONE_TARGET: usize = ROLES + 1;

pub struct Job {
    pub round: Arc<Round>,
    pub body: Arc<Vec<u8>>,
}

pub struct Round {
    pub k: usize,
    pub pieces: usize,
    pub scope: Scope,
    pub gate: Gate,
    pub armed: AtomicUsize,
    pub abort: AtomicBool,
    pub roles: [Role; ROLES],
    pub resident_roots: [Summary; 3],
    pub joined: AtomicU64,
    pub resident_ns: AtomicU64,
    done: AtomicUsize,
    failed: Mutex<Option<String>>,
}

impl Round {
    pub fn new(k: usize, pieces: usize, scope: Scope, resident_roots: [Summary; 3]) -> Self {
        let depth = depth(k);
        Self {
            k,
            pieces,
            scope,
            gate: Gate::new(),
            armed: AtomicUsize::new(0),
            abort: AtomicBool::new(false),
            roles: std::array::from_fn(|_| Role::new(k, depth)),
            resident_roots,
            joined: AtomicU64::new(NONE),
            resident_ns: AtomicU64::new(NONE),
            done: AtomicUsize::new(0),
            failed: Mutex::new(None),
        }
    }

    pub fn fail(&self, message: String) {
        let mut slot = self.failed.lock().expect("round lock is not poisoned");
        if slot.is_none() {
            *slot = Some(message);
        }
        drop(slot);
        self.abort.store(true, Ordering::Release);
        self.gate.wake();
    }

    pub fn failed(&self) -> Option<String> {
        self.failed
            .lock()
            .expect("round lock is not poisoned")
            .clone()
    }

    pub fn complete(&self) -> bool {
        let issuer_ready = self.roles[ISSUER].ready.load(Ordering::Acquire);
        let joined = self.joined.load(Ordering::Acquire);
        let resident = self.resident_ns.load(Ordering::Acquire);
        let first = self.roles[OWNER_A].compare.load(Ordering::Acquire);
        let second = self.roles[OWNER_B].compare.load(Ordering::Acquire);
        [issuer_ready, joined, resident, first, second]
            .iter()
            .all(|&stamp| stamp != NONE)
            && self.done.load(Ordering::Acquire) == DONE_TARGET
    }

    pub fn collect(
        &self,
        generation: u64,
        prepare_ns: u64,
        resident_prepare_ns: u64,
        arm_ns: u64,
    ) -> Result<Row, String> {
        let lanes = [
            self.roles[ISSUER].lane_records()?,
            self.roles[OWNER_A].lane_records()?,
            self.roles[OWNER_B].lane_records()?,
        ];
        let roots = [
            Root::of(&self.roles[ISSUER].root()?),
            Root::of(&self.roles[OWNER_A].root()?),
            Root::of(&self.roles[OWNER_B].root()?),
        ];
        let level_ns = [
            self.roles[ISSUER].levels(),
            self.roles[OWNER_A].levels(),
            self.roles[OWNER_B].levels(),
        ];
        let bind_ns = [
            self.roles[ISSUER].bind.load(Ordering::Acquire),
            self.roles[OWNER_A].bind.load(Ordering::Acquire),
            self.roles[OWNER_B].bind.load(Ordering::Acquire),
        ];
        let issuer_ns = self.roles[ISSUER].ready.load(Ordering::Acquire);
        let ready_ns = [
            self.roles[OWNER_A].ready.load(Ordering::Acquire),
            self.roles[OWNER_B].ready.load(Ordering::Acquire),
        ];
        let compare_ns = [
            self.roles[OWNER_A].compare.load(Ordering::Acquire),
            self.roles[OWNER_B].compare.load(Ordering::Acquire),
        ];
        let joined_ns = self.joined.load(Ordering::Acquire);
        let resident_ns = self.resident_ns.load(Ordering::Acquire);
        let stamps = [
            issuer_ns,
            ready_ns[0],
            ready_ns[1],
            compare_ns[0],
            compare_ns[1],
            joined_ns,
            resident_ns,
            bind_ns[0],
            bind_ns[1],
            bind_ns[2],
        ];
        if stamps.contains(&NONE) || self.done.load(Ordering::Acquire) != DONE_TARGET {
            return Err("the round is missing a completion stamp".into());
        }
        let local_ns = compare_ns[0].max(compare_ns[1]);
        Ok(Row {
            k: self.k as u32,
            pieces: self.pieces as u32,
            generation,
            warmup: generation == 0,
            local_ns,
            joined_ns,
            resident_ns,
            issuer_ns,
            local_debit_ns: local_ns + DEBIT_NS,
            joined_debit_ns: joined_ns + DEBIT_NS,
            resident_debit_ns: resident_ns + DEBIT_NS,
            issuer_debit_ns: issuer_ns + DEBIT_NS,
            prepare_ns,
            arm_ns,
            resident_prepare_ns,
            ready_ns,
            compare_ns,
            bind_ns,
            level_ns,
            lanes,
            roots,
            owners_agree: true,
        })
    }
}

pub struct Group {
    senders: Vec<Sender<Job>>,
    handles: Vec<JoinHandle<()>>,
    k: usize,
}

impl Group {
    pub fn spawn(k: usize) -> Result<Self, String> {
        let mut senders = Vec::with_capacity(ROLES * k);
        let mut handles = Vec::with_capacity(ROLES * k);
        for role in 0..ROLES {
            for lane in 0..k {
                let (sender, receiver) = mpsc::channel();
                let name = format!("ingress-{role}-{lane}-{k}");
                let handle = std::thread::Builder::new()
                    .name(name)
                    .stack_size(256 * 1024)
                    .spawn(move || lane_loop(role, lane, k, receiver))
                    .map_err(|error| format!("cannot prepose a lane worker: {error}"))?;
                senders.push(sender);
                handles.push(handle);
            }
        }
        Ok(Self {
            senders,
            handles,
            k,
        })
    }

    pub fn dispatch(
        &self,
        round: &Arc<Round>,
        streams: &[Arc<Vec<u8>>; ROLES],
    ) -> Result<(), String> {
        for role in 0..ROLES {
            for lane in 0..self.k {
                let job = Job {
                    round: Arc::clone(round),
                    body: Arc::clone(&streams[role]),
                };
                if self.senders[role * self.k + lane].send(job).is_err() {
                    round.fail("a pre-posted lane worker is gone".into());
                    return Err("a pre-posted lane worker is gone".into());
                }
            }
        }
        Ok(())
    }
}

impl Drop for Group {
    fn drop(&mut self) {
        self.senders.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn lane_loop(role: usize, lane: usize, k: usize, receiver: Receiver<Job>) {
    while let Ok(job) = receiver.recv() {
        let round = &job.round;
        if round.abort.load(Ordering::Acquire) {
            continue;
        }
        round.armed.fetch_add(1, Ordering::AcqRel);
        let origin = match round.gate.wait(ARM_WAIT, &round.abort) {
            Ok(origin) => origin,
            Err(message) => {
                round.fail(message);
                continue;
            }
        };
        if let Err(message) = lane_work(role, lane, k, job.body.as_ref(), round, origin) {
            round.fail(message);
        }
    }
}

fn lane_work(
    role: usize,
    lane: usize,
    k: usize,
    body: &[u8],
    round: &Round,
    origin: Instant,
) -> Result<(), String> {
    if round.k != k {
        return Err("a lane worker received a different stripe width".into());
    }
    if body.len() != BODY_BYTES {
        return Err("a lane worker received a wrong-length byte copy".into());
    }
    let state = &round.roles[role];
    let stripe = stripe_bytes(k) as usize;
    let piece = piece_bytes(k, round.pieces) as usize;
    let start = lane * stripe;
    let mut leaf = Leaf::new(round.scope, start as u32);
    let mut first_ns = 0u64;
    let mut last_ns = 0u64;
    let mut starts = Vec::with_capacity(round.pieces);
    for index in 0..round.pieces {
        let scheduled = origin + Duration::from_nanos(((index + 1) * piece) as u64);
        wait_until(scheduled)?;
        starts.push(origin.elapsed().as_nanos() as u64);
        let from = start + index * piece;
        leaf.push(&body[from..from + piece])
            .map_err(|message| message.to_string())?;
        let stamp = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        if index == 0 {
            first_ns = stamp;
        }
        last_ns = stamp;
    }
    let summary = leaf.finish().map_err(|message| message.to_string())?;
    let finish_ns = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    state.set_lane(
        lane,
        LaneRec {
            starts,
            first_ns,
            last_ns,
            finish_ns,
            digest: summary.digest,
        },
    )?;
    state.reduce(lane, summary, origin, &round.abort, origin + ROLE_WAIT)?;
    if lane == 0 {
        compare(role, round, origin, state)?;
    }
    if role == ISSUER && lane == 2 {
        let deadline = Instant::now() + ROLE_WAIT;
        round.roles[ISSUER].wait_root(&round.abort, deadline)?;
        let started = Instant::now();
        let checked = resident_check(&round.resident_roots, round.scope);
        let elapsed = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        round.resident_ns.store(elapsed, Ordering::Release);
        checked?;
        round.done.fetch_add(1, Ordering::AcqRel);
    }
    Ok(())
}

fn compare(role: usize, round: &Round, origin: Instant, state: &Role) -> Result<(), String> {
    let root = state.reduced()?;
    let started = Instant::now();
    let bound = bind(&root, round.scope);
    let bind_ns = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    bound?;
    let ready_ns = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
    state.publish(root, ready_ns, bind_ns)?;
    if role == ISSUER {
        let deadline = Instant::now() + ROLE_WAIT;
        let first_owner = round.roles[OWNER_A].wait_root(&round.abort, deadline)?;
        let second_owner = round.roles[OWNER_B].wait_root(&round.abort, deadline)?;
        let compared = central_compare(&root, &[first_owner, second_owner]);
        let elapsed = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        round.joined.store(elapsed, Ordering::Release);
        compared?;
    } else {
        let deadline = Instant::now() + ROLE_WAIT;
        let issuer_root = round.roles[ISSUER].wait_root(&round.abort, deadline)?;
        let compared = root.require(&issuer_root);
        let elapsed = origin.elapsed().as_nanos().min(u64::MAX as u128) as u64;
        state.compare.store(elapsed, Ordering::Release);
        compared.map_err(|message| message.to_string())?;
    }
    round.done.fetch_add(1, Ordering::AcqRel);
    Ok(())
}
