//! Persistent stripe workers. Threads exist before timing, a job is handed over
//! through a mutex-guarded slot and completion is signalled on a condition
//! variable, so no worker spins and no thread is created inside a trial.

use crate::model::{self, Bodies, Delivery, Digest32, OWNERS, Scope, WORKERS};
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const STALL: Duration = Duration::from_secs(10);

#[derive(Clone, Copy)]
struct Job {
    scope: Scope,
    owner: u32,
    stripe: u32,
}

#[derive(Clone, Copy)]
struct Done {
    work_ns: u64,
    receipt: Digest32,
}

#[derive(Default)]
struct State {
    job: Option<Job>,
    done: Option<Done>,
    closing: bool,
}

struct Signal {
    state: Mutex<State>,
    ready: Condvar,
    finished: Condvar,
}

pub struct Sample {
    pub arrivals: Vec<Delivery>,
    pub owners_ns: Vec<u64>,
}

pub struct Pool {
    workers: Vec<(Arc<Signal>, JoinHandle<()>)>,
}

impl Pool {
    pub fn new(bodies: [Bodies; OWNERS]) -> Self {
        let workers = (0..WORKERS)
            .map(|_| {
                let signal = Arc::new(Signal {
                    state: Mutex::new(State::default()),
                    ready: Condvar::new(),
                    finished: Condvar::new(),
                });
                let served = [bodies[0].clone(), bodies[1].clone()];
                let worker = signal.clone();
                (signal, thread::spawn(move || serve(&worker, &served)))
            })
            .collect();
        Self { workers }
    }

    /// One job per live stripe path: `k` workers of each owner. Owner 0 owns
    /// workers `0..8`, owner 1 owns `8..16`, so thread ownership never changes;
    /// receipts are placed in `owner, stripe` slot order.
    pub fn dispatch(&self, scope: Scope) -> Result<Sample, &'static str> {
        let k = scope.k as usize;
        let per_owner = WORKERS / OWNERS;
        let jobs: Vec<(usize, usize, u32, u32)> = (0..OWNERS)
            .flat_map(|owner| {
                (0..k).map(move |stripe| {
                    (
                        owner * k + stripe,
                        owner * per_owner + stripe,
                        owner as u32,
                        stripe as u32,
                    )
                })
            })
            .collect();
        for &(_, worker, owner, stripe) in &jobs {
            send(
                &self.workers[worker].0,
                Job {
                    scope,
                    owner,
                    stripe,
                },
            );
        }
        let mut arrivals: Vec<Option<Delivery>> = vec![None; jobs.len()];
        let mut owners_ns = vec![0u64; jobs.len()];
        for &(slot, worker, _, _) in &jobs {
            let done = wait(&self.workers[worker].0)?;
            arrivals[slot] = Some(Delivery {
                slot: slot as u32,
                receipt: done.receipt,
            });
            owners_ns[slot] = done.work_ns;
        }
        let arrivals = arrivals
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or("missing stripe delivery")?;
        Ok(Sample {
            arrivals,
            owners_ns,
        })
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        for (signal, _) in &self.workers {
            signal.state.lock().expect("worker state").closing = true;
            signal.ready.notify_all();
        }
        for (_, handle) in self.workers.drain(..) {
            let _ = handle.join();
        }
    }
}

fn send(signal: &Signal, job: Job) {
    let mut state = signal.state.lock().expect("worker state");
    state.job = Some(job);
    signal.ready.notify_one();
}

fn wait(signal: &Signal) -> Result<Done, &'static str> {
    let mut state = signal.state.lock().expect("worker state");
    loop {
        if let Some(done) = state.done.take() {
            return Ok(done);
        }
        let (next, timeout) = signal
            .finished
            .wait_timeout(state, STALL)
            .expect("worker state");
        state = next;
        if timeout.timed_out() && state.done.is_none() {
            return Err("stripe worker stalled");
        }
    }
}

fn serve(signal: &Signal, bodies: &[Bodies; OWNERS]) {
    loop {
        let job = {
            let mut state = signal.state.lock().expect("worker state");
            loop {
                if state.closing {
                    return;
                }
                if let Some(job) = state.job.take() {
                    break job;
                }
                state = signal.ready.wait(state).expect("worker state");
            }
        };
        let start = Instant::now();
        let body = &bodies[job.owner as usize][job.scope.generation as usize];
        let receipt = model::receipt(job.scope, job.owner as usize, job.stripe as usize, body);
        let work_ns = u64::try_from(start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        let mut state = signal.state.lock().expect("worker state");
        state.done = Some(Done { work_ns, receipt });
        signal.finished.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_trial_covers_the_longest_worker() {
        let bodies = Arc::new(vec![model::body(0)]);
        let pool = Pool::new([bodies.clone(), bodies.clone()]);
        let scope = Scope {
            k: 2,
            generation: 0,
            position: 0,
        };
        let expected = model::expect(scope, &bodies[0]);
        let start = Instant::now();
        let sample = pool.dispatch(scope).unwrap();
        let wall = u64::try_from(start.elapsed().as_nanos()).unwrap();
        assert_eq!(model::authenticate(&expected, &sample.arrivals), Ok(()));
        assert_eq!(sample.owners_ns.len(), 4);
        assert!(sample.owners_ns.iter().all(|ns| *ns > 0));
        assert!(wall >= sample.owners_ns.iter().copied().max().unwrap());
    }

    #[test]
    fn every_width_reuses_the_same_persistent_workers() {
        let bodies = Arc::new(vec![model::body(0)]);
        let pool = Pool::new([bodies.clone(), bodies.clone()]);
        for k in [1u32, 8, 2, 4, 1] {
            let scope = Scope {
                k,
                generation: 0,
                position: 8 + k,
            };
            let expected = model::expect(scope, &bodies[0]);
            let start = Instant::now();
            let sample = pool.dispatch(scope).unwrap();
            let wall = u64::try_from(start.elapsed().as_nanos()).unwrap();
            assert_eq!(model::authenticate(&expected, &sample.arrivals), Ok(()));
            assert_eq!(sample.owners_ns.len(), 2 * k as usize);
            assert!(wall >= sample.owners_ns.iter().copied().max().unwrap());
        }
    }
}
