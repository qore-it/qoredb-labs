use super::{Delivery, Subscriber};
use crate::{Error, PageLimits, Result, Store};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub(crate) struct Live(Arc<Signal>);

pub(super) struct Signal {
    head: Mutex<Option<u64>>,
    changed: Condvar,
}

impl Signal {
    pub(super) fn open(&self) -> bool {
        self.head
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }
}

impl Live {
    pub(super) fn new() -> Self {
        Self(Arc::new(Signal {
            head: Mutex::new(Some(0)),
            changed: Condvar::new(),
        }))
    }

    pub(super) fn signal(&self) -> Arc<Signal> {
        Arc::clone(&self.0)
    }

    fn publish(&self, head: Option<u64>) {
        *self.0.head.lock().unwrap_or_else(|e| e.into_inner()) = head;
        self.0.changed.notify_all();
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.publish(None);
    }
}

impl Store {
    pub(crate) fn notify_subscribers(&self, through: u64) {
        if let Some(service) = self.live.get() {
            service.publish(Some(through));
        }
    }
}

impl Subscriber {
    /// Long poll for one batch. Sleeps without a snapshot or open-file lease.
    /// The timeout limits waiting for input, not I/O on a ready delivery.
    pub fn wait(&self, limits: PageLimits, timeout: Duration) -> Result<Delivery> {
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or(Error::Invalid("wait deadline out of range"))?;
        loop {
            let page = self.poll(limits)?;
            if page.token.is_some() || Instant::now() >= deadline {
                return Ok(page);
            }
            let seen = page.cut.sequence;
            let head = self.signal.head.lock().unwrap_or_else(|e| e.into_inner());
            let (head, _) = self
                .signal
                .changed
                .wait_timeout_while(
                    head,
                    deadline.saturating_duration_since(Instant::now()),
                    |head| head.is_some_and(|seq| seq <= seen),
                )
                .unwrap_or_else(|e| e.into_inner());
            if head.is_none() {
                return Err(Error::Invalid("subscription source closed"));
            }
        }
    }
}
