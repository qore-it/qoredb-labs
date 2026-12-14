use super::{Local, Peers};
use crate::{Result, checked};
use qoredb::{AuditBudget, AuditLane, AuditProgress, PageLimits};
use serde::Serialize;
use std::time::{Duration, Instant};

#[derive(Serialize)]
pub struct Sample {
    pub member: usize,
    pub domain_slot: u64,
    pub elapsed_ns: u64,
    pub progress: AuditProgress,
}

pub struct Audit {
    peers: Peers,
    lanes: Vec<(usize, AuditLane)>,
    samples: Vec<Sample>,
    start: Instant,
}

impl Local {
    pub fn audit(&self) -> Result<Audit> {
        let mut lanes = vec![];
        let start = Instant::now();
        for id in 0..3 {
            if let Some(voter) = self.peers.lock(id)?.as_ref() {
                let reader = checked(voter.ledger_auditor())?;
                let lane = AuditLane::start(
                    reader,
                    AuditBudget {
                        limits: PageLimits {
                            rows: 4,
                            ..PageLimits::default()
                        },
                        interval: Duration::from_millis(2),
                    },
                )
                .map_err(|e| e.to_string())?;
                lanes.push((id, lane));
            }
        }
        let mut lane = Audit {
            peers: self.peers.clone(),
            start,
            lanes,
            samples: vec![],
        };
        lane.publish()?;
        Ok(lane)
    }
}

impl Audit {
    pub fn publish(&mut self) -> Result<()> {
        for (id, lane) in &self.lanes {
            let guard = self.peers.lock(*id)?;
            let voter = guard.as_ref().ok_or("voter closed during audit")?;
            let tip = checked(voter.ledger_cut())?;
            let slot = checked(voter.snapshot())?.head.slot;
            lane.publish(tip).map_err(|e| e.to_string())?;
            let progress = lane.progress();
            if let Some(e) = &progress.failure {
                return Err(e.clone());
            }
            self.samples.push(Sample {
                member: *id,
                domain_slot: slot,
                elapsed_ns: super::elapsed(self.start),
                progress,
            });
        }
        Ok(())
    }

    pub fn drain(mut self, timeout: Duration) -> Result<Vec<Sample>> {
        self.publish()?;
        let finish = Instant::now()
            .checked_add(timeout)
            .ok_or("audit deadline overflow")?;
        loop {
            let mut done = true;
            for (_, lane) in &self.lanes {
                let state = lane.progress();
                if let Some(e) = state.failure {
                    return Err(e);
                }
                done &= state
                    .target
                    .is_some_and(|c| c.sequence == state.audited_through);
            }
            if done {
                break;
            }
            let remaining = finish
                .checked_duration_since(Instant::now())
                .ok_or("ledger audit debt")?;
            std::thread::park_timeout(remaining.min(Duration::from_millis(2)));
        }
        for (member, lane) in self.lanes {
            let progress = lane.stop().map_err(|e| e.to_string())?;
            let guard = self.peers.lock(member)?;
            let voter = guard.as_ref().ok_or("voter detached")?;
            let current = checked(voter.ledger_cut())?;
            if Some(current) != progress.target
                || progress.audited_through != current.sequence
                || progress.failure.is_some()
            {
                return Err("ledger moved during audit drain".into());
            }
            self.samples.push(Sample {
                member,
                domain_slot: checked(voter.snapshot())?.head.slot,
                elapsed_ns: super::elapsed(self.start),
                progress,
            });
        }
        Ok(self.samples)
    }
}
