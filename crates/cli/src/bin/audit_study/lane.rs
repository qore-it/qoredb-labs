//! Inline and separate audit lanes over the same `AuditReader` lease.
//!
//! The separate arm is the product `AuditLane`. The inline arm mirrors its
//! published-cut coalescing, page budget, minimum spacing between page starts
//! and progress accounting, but runs `audit_page` on the foreground thread.
//! The off arm is a negative control: it holds no reader, page or worker and
//! only records monotonically published cuts with a zero audit cursor.

use std::time::{Duration, Instant};

use qoredb::{
    AuditBudget, AuditLane, AuditPage, AuditProgress, AuditReader, Cut, PageLimits, StoreId,
};

use super::{LaneKind, Result, elapsed_ns};

/// The measured audit state, with the same fields as `AuditProgress`.
#[derive(Clone, Debug)]
pub struct Progress {
    pub target: Option<Cut>,
    pub audited_through: u64,
    pub pages: u64,
    pub events: u64,
    pub decoded_bytes: u64,
    pub service_ns: u64,
    pub peak_lag: u64,
    pub in_flight: bool,
    pub failure: Option<String>,
}

impl Progress {
    pub fn from_product(product: AuditProgress) -> Self {
        Self {
            target: product.target,
            audited_through: product.audited_through,
            pages: product.pages,
            events: product.events,
            decoded_bytes: product.decoded_bytes,
            service_ns: product.service_ns,
            peak_lag: product.peak_lag,
            in_flight: product.in_flight,
            failure: product.failure,
        }
    }
}

/// Foreground audit lane with the product lane's scheduling rules.
pub struct InlineLane {
    reader: AuditReader,
    limits: PageLimits,
    interval: Duration,
    last_start: Option<Instant>,
    target: Option<Cut>,
    target_offered: Option<Instant>,
    audited_through: u64,
    pages: u64,
    events: u64,
    decoded_bytes: u64,
    service_ns: u64,
    peak_lag: u64,
    failure: Option<String>,
}

impl InlineLane {
    pub fn new(reader: AuditReader, budget: AuditBudget) -> Self {
        Self {
            reader,
            limits: budget.limits,
            interval: budget.interval,
            last_start: None,
            target: None,
            target_offered: None,
            audited_through: 0,
            pages: 0,
            events: 0,
            decoded_bytes: 0,
            service_ns: 0,
            peak_lag: 0,
            failure: None,
        }
    }

    pub fn publish(&mut self, cut: Cut) -> Result<()> {
        if cut.store_id != self.reader.store_id() {
            return Err("audit cut belongs to another store".into());
        }
        if let Some(failure) = &self.failure {
            return Err(format!("inline audit lane has failed: {failure}"));
        }
        if let Some(target) = self.target {
            if cut.sequence < target.sequence {
                return Err("audit cut moved backward".into());
            }
            if cut.sequence == target.sequence {
                return Ok(());
            }
        }
        self.target = Some(cut);
        self.target_offered = Some(Instant::now());
        self.peak_lag = self
            .peak_lag
            .max(cut.sequence.saturating_sub(self.audited_through));
        Ok(())
    }

    /// Earliest instant at which another page may start, or `None` when there
    /// is no outstanding debt or the lane has failed.
    pub fn next_due(&self) -> Option<Instant> {
        let target = self.target?;
        if self.failure.is_some() || self.audited_through >= target.sequence {
            return None;
        }
        let offered = self.target_offered.unwrap_or_else(Instant::now);
        let cadence = match self.last_start {
            Some(last) => last + self.interval,
            None => offered,
        };
        Some(cadence.max(offered))
    }

    /// Runs one bounded page if the interval has elapsed. Returns whether a
    /// page was attempted.
    pub fn run_due(&mut self, now: Instant) -> Result<bool> {
        let Some(target) = self.target else {
            return Ok(false);
        };
        if self.failure.is_some() || self.audited_through >= target.sequence {
            return Ok(false);
        }
        let eligible = {
            let offered = self.target_offered.unwrap_or_else(Instant::now);
            let cadence = match self.last_start {
                Some(last) => last + self.interval,
                None => offered,
            };
            cadence.max(offered)
        };
        if now < eligible {
            return Ok(false);
        }
        let started = Instant::now();
        self.last_start = Some(started);
        let result = self
            .reader
            .audit_page(target, self.audited_through, self.limits);
        let service = elapsed_ns(started);
        self.service_ns = self.service_ns.saturating_add(service);
        match result {
            Ok(page) => {
                let through = match check_page(&page, target, self.audited_through) {
                    Ok(through) => through,
                    Err(reason) => {
                        self.failure = Some(reason.to_owned());
                        return Err(self.failure.clone().unwrap_or_default());
                    }
                };
                self.pages = self.pages.saturating_add(1);
                self.events = self.events.saturating_add(page.events as u64);
                self.decoded_bytes = self.decoded_bytes.saturating_add(page.decoded_bytes as u64);
                self.audited_through = self.audited_through.max(through);
                Ok(true)
            }
            Err(error) => {
                self.failure = Some(error.to_string());
                Err(self.failure.clone().unwrap_or_default())
            }
        }
    }

    pub fn progress(&self) -> Progress {
        Progress {
            target: self.target,
            audited_through: self.audited_through,
            pages: self.pages,
            events: self.events,
            decoded_bytes: self.decoded_bytes,
            service_ns: self.service_ns,
            peak_lag: self.peak_lag,
            in_flight: false,
            failure: self.failure.clone(),
        }
    }

    pub fn stop(self) -> Progress {
        self.progress()
    }
}

/// Negative-control cursor with no audit lease, page or worker.
pub struct OffLane {
    store_id: StoreId,
    target: Option<Cut>,
    peak_lag: u64,
}

impl OffLane {
    pub fn new(store_id: StoreId) -> Self {
        Self {
            store_id,
            target: None,
            peak_lag: 0,
        }
    }

    pub fn publish(&mut self, cut: Cut) -> Result<()> {
        if cut.store_id != self.store_id {
            return Err("audit cut belongs to another store".into());
        }
        if let Some(target) = self.target {
            if cut.sequence < target.sequence {
                return Err("audit cut moved backward".into());
            }
            if cut.sequence == target.sequence {
                return Ok(());
            }
        }
        self.target = Some(cut);
        self.peak_lag = self.peak_lag.max(cut.sequence);
        Ok(())
    }

    pub fn progress(&self) -> Progress {
        Progress {
            target: self.target,
            audited_through: 0,
            pages: 0,
            events: 0,
            decoded_bytes: 0,
            service_ns: 0,
            peak_lag: self.peak_lag,
            in_flight: false,
            failure: None,
        }
    }
}

pub enum Lane {
    Inline(InlineLane),
    Separate(AuditLane),
    Off(OffLane),
}

impl Lane {
    pub fn start(kind: LaneKind, reader: AuditReader, budget: AuditBudget) -> Result<Self> {
        match kind {
            LaneKind::Inline => Ok(Self::Inline(InlineLane::new(reader, budget))),
            LaneKind::Separate => AuditLane::start(reader, budget)
                .map(Self::Separate)
                .map_err(|error| error.to_string()),
            LaneKind::Off => Err("off lane takes no audit reader".into()),
        }
    }

    pub fn start_off(store_id: StoreId) -> Self {
        Self::Off(OffLane::new(store_id))
    }

    pub fn publish(&mut self, cut: Cut) -> Result<()> {
        match self {
            Self::Inline(lane) => lane.publish(cut),
            Self::Separate(lane) => lane.publish(cut).map_err(|error| error.to_string()),
            Self::Off(lane) => lane.publish(cut),
        }
    }

    pub fn next_due(&self) -> Option<Instant> {
        match self {
            Self::Inline(lane) => lane.next_due(),
            Self::Separate(_) | Self::Off(_) => None,
        }
    }

    pub fn run_due(&mut self, now: Instant) -> Result<bool> {
        match self {
            Self::Inline(lane) => lane.run_due(now),
            Self::Separate(_) | Self::Off(_) => Ok(false),
        }
    }

    pub fn progress(&self) -> Progress {
        match self {
            Self::Inline(lane) => lane.progress(),
            Self::Separate(lane) => Progress::from_product(lane.progress()),
            Self::Off(lane) => lane.progress(),
        }
    }

    pub fn stop(self) -> Result<Progress> {
        match self {
            Self::Inline(lane) => Ok(lane.stop()),
            Self::Separate(lane) => lane
                .stop()
                .map(Progress::from_product)
                .map_err(|error| error.to_string()),
            Self::Off(lane) => Ok(lane.progress()),
        }
    }
}

fn check_page(page: &AuditPage, target: Cut, after: u64) -> std::result::Result<u64, &'static str> {
    if page.cut != target {
        return Err("audit page returned another cut");
    }
    if page.after != after {
        return Err("audit page returned another cursor");
    }
    if after >= target.sequence {
        return Err("audit page was scheduled outside its target");
    }
    let through = page.next.unwrap_or(target.sequence);
    if through <= after || through > target.sequence {
        return Err("audit page cursor did not advance within its target");
    }
    let transactions =
        u64::try_from(page.transactions).map_err(|_| "audit page transaction count exceeds u64")?;
    if transactions != through - after {
        return Err("audit page does not cover exactly its cursor interval");
    }
    if page.decoded_bytes == 0 {
        return Err("audit page decoded no frame bytes");
    }
    if page.events < page.transactions {
        return Err("audit page has fewer events than transactions");
    }
    Ok(through)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb::{Store, StoreOptions};

    #[test]
    fn inline_lane_audits_to_the_published_cut() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("store");
        let mut store = Store::create(&root, StoreOptions::default()).unwrap();
        for sequence in 1..=3u64 {
            let request = qoredb::CommitRequest {
                request_id: format!("t/{sequence}"),
                mutations: vec![qoredb::Mutation {
                    entity: format!("e/{}", sequence % 2),
                    event_time: Some(sequence as i64),
                    operation: qoredb::Operation::Put {
                        payload: format!("p{sequence}"),
                    },
                }],
            };
            store.commit(&request).unwrap();
        }
        let cut = store.pin(None).unwrap();
        let reader = store.audit_reader().unwrap();
        let budget = AuditBudget {
            limits: PageLimits {
                rows: 2,
                ..PageLimits::default()
            },
            interval: Duration::from_micros(1),
        };
        let mut lane = InlineLane::new(reader, budget);
        lane.publish(cut).unwrap();
        let mut attempts = 0;
        while lane.next_due().is_some() && attempts < 16 {
            lane.run_due(Instant::now()).unwrap();
            std::thread::sleep(Duration::from_micros(200));
            attempts += 1;
        }
        let progress = lane.progress();
        assert_eq!(progress.audited_through, cut.sequence);
        assert!(progress.pages > 0);
        assert!(progress.events >= 3);
        assert!(progress.failure.is_none());
    }

    #[test]
    fn publish_refuses_a_backward_cut() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::create(temp.path().join("store"), StoreOptions::default()).unwrap();
        let cut = store.pin(None).unwrap();
        let reader = store.audit_reader().unwrap();
        let mut lane = InlineLane::new(
            reader,
            AuditBudget {
                limits: PageLimits::default(),
                interval: Duration::from_millis(1),
            },
        );
        lane.publish(Cut { sequence: 0, ..cut }).unwrap();
        let later = Cut { sequence: 1, ..cut };
        lane.publish(later).unwrap();
        assert!(lane.publish(Cut { sequence: 0, ..cut }).is_err());
    }

    #[test]
    fn off_lane_holds_only_monotonic_cuts_with_zero_audit_work() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::create(temp.path().join("store"), StoreOptions::default()).unwrap();
        let store_id = store.info().unwrap().store_id;
        let mut lane = OffLane::new(store_id);
        lane.publish(Cut {
            store_id,
            sequence: 3,
        })
        .unwrap();
        lane.publish(Cut {
            store_id,
            sequence: 5,
        })
        .unwrap();
        assert!(
            lane.publish(Cut {
                store_id,
                sequence: 4,
            })
            .is_err()
        );
        let progress = lane.progress();
        assert_eq!(progress.target.map(|cut| cut.sequence), Some(5));
        assert_eq!(progress.audited_through, 0);
        assert_eq!(progress.pages, 0);
        assert_eq!(progress.events, 0);
        assert_eq!(progress.decoded_bytes, 0);
        assert_eq!(progress.service_ns, 0);
        assert_eq!(progress.peak_lag, 5);
        assert!(!progress.in_flight);
        assert!(progress.failure.is_none());
    }
}
