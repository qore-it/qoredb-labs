//! Test-only completion timestamps at the actual verified cursor update.
use super::{AuditLane, AuditPage, Cut, Error, Result, check_page, lock};
use std::time::{Duration, Instant};

pub(crate) struct Mark {
    pub start: Instant,
    pub done: Instant,
    pub target: u64,
    pub after: u64,
    pub through: u64,
    pub events: u64,
    pub logical: u64,
    pub decoded: u64,
}

impl Mark {
    pub(super) fn credit(start: Instant, page: &AuditPage, through: u64) -> Self {
        Self {
            start,
            done: Instant::now(),
            target: page.cut.sequence,
            after: page.after,
            through,
            events: page.events as u64,
            logical: page.logical_payload_bytes,
            decoded: page.decoded_bytes as u64,
        }
    }

    pub(crate) fn inline(
        start: Instant,
        page: &AuditPage,
        target: Cut,
        after: u64,
    ) -> Result<Self> {
        let through = check_page(page, target, after).map_err(Error::Corrupt)?;
        Ok(Self::credit(start, page, through))
    }
}

impl AuditLane {
    pub(crate) fn track_pages(&self) {
        let mut state = lock(&self.shared.state);
        assert!(state.target.is_none() && state.marks.is_none());
        state.marks = Some(Vec::new());
    }

    pub(crate) fn drain_marks(&self, target: Cut, bound: Duration) -> Result<Vec<Mark>> {
        let state = lock(&self.shared.state);
        if state.target != Some(target) || state.marks.is_none() {
            return Err(Error::Invalid("audit target not published"));
        }
        let (mut state, _) = self
            .shared
            .idle
            .wait_timeout_while(state, bound, |s| {
                s.audited_through < target.sequence && !s.stopped && s.failure.is_none()
            })
            .map_err(|_| Error::NeedsRecovery)?;
        if let Some(error) = &state.failure {
            return Err(Error::Storage(error.clone()));
        }
        if state.audited_through != target.sequence || state.in_flight {
            return Err(Error::Limit("audit drain incomplete"));
        }
        Ok(std::mem::take(state.marks.as_mut().unwrap()))
    }
}
