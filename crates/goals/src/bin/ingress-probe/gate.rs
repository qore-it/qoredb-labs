//! A shared absolute round origin and bounded waits for scheduled release.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Short bounded advance warning: the origin is published this far ahead.
pub const ADVANCE: Duration = Duration::from_millis(5);
const SPIN: Duration = Duration::from_micros(200);
const SPIN_LIMIT: u64 = 100_000_000;

pub struct Gate {
    origin: Mutex<Option<Instant>>,
    published: Condvar,
}

impl Default for Gate {
    fn default() -> Self {
        Self {
            origin: Mutex::new(None),
            published: Condvar::new(),
        }
    }
}

impl Gate {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn publish(&self, origin: Instant) {
        *self.origin.lock().expect("gate lock is not poisoned") = Some(origin);
        self.published.notify_all();
    }

    pub fn wake(&self) {
        self.published.notify_all();
    }

    pub fn wait(&self, timeout: Duration, abort: &AtomicBool) -> Result<Instant, String> {
        let deadline = Instant::now() + timeout;
        let mut origin = self.origin.lock().expect("gate lock is not poisoned");
        loop {
            if let Some(origin) = *origin {
                return Ok(origin);
            }
            if abort.load(Ordering::Acquire) {
                return Err("round aborted before the origin was published".into());
            }
            let now = Instant::now();
            if now >= deadline {
                return Err("the round origin was not published".into());
            }
            let (next, _) = self
                .published
                .wait_timeout(origin, (deadline - now).min(Duration::from_millis(5)))
                .expect("gate lock is not poisoned");
            origin = next;
        }
    }
}

/// Wait until `deadline`, sleeping away anything beyond a short spin window.
pub fn wait_until(deadline: Instant) -> Result<(), String> {
    let mut spins = 0u64;
    loop {
        let now = Instant::now();
        if now >= deadline {
            return Ok(());
        }
        let left = deadline - now;
        if left > SPIN {
            std::thread::park_timeout(left - SPIN);
        } else {
            std::hint::spin_loop();
            spins += 1;
            if spins > SPIN_LIMIT {
                return Err("the scheduled release spin exceeded its bound".into());
            }
        }
    }
}
