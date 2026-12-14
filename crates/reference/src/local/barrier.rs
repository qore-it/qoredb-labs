use super::{Local, Peers, Publication, Result, checked, elapsed};
use qoredb::quorum::Head;
use serde::{Deserialize, Serialize};
use std::{thread, time::Instant};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Install {
    pub member: usize,
    pub through: u64,
    pub debt: u64,
    pub service_ns: u64,
    pub wait_ns: u64,
    pub commits: u64,
}

impl Peers {
    fn install(&self, member: usize, head: &Head) -> Result<Install> {
        let waiting = Instant::now();
        let mut lock = self.lock(member)?;
        let wait_ns = elapsed(waiting);
        let voter = lock.as_mut().ok_or("absent voter")?;
        let start = Instant::now();
        let before = checked(voter.projection())?;
        if before.mode != Publication::Suffix || &before.head != head {
            return Err("unfenced serving barrier".into());
        }
        checked(voter.flush_projection())?;
        let installed = checked(voter.projection())?;
        if installed.durable != head.slot || installed.debt != 0 || &installed.head != head {
            return Err("voter did not install serving state".into());
        }
        let service_ns = elapsed(start);
        Ok(Install {
            member,
            through: head.slot,
            debt: before.debt,
            wait_ns,
            service_ns,
            commits: installed.work.catalog_commits - before.work.catalog_commits,
        })
    }
}

impl Local {
    /// Local experiment with the original two donors, after retiring member zero.
    pub fn defer_donors(&mut self, defer: bool) -> Result<()> {
        if self.config.generation != 1 || self.peers.lock(0)?.is_some() {
            return Err("expected a detached voter".into());
        }
        for id in [1, 2] {
            let mut guard = self.peers.lock(id)?;
            let voter = guard.as_mut().ok_or("missing donor")?;
            checked(voter.defer_install(defer))?;
        }
        Ok(())
    }

    pub fn install_donors(&mut self) -> Result<[Install; 2]> {
        let head = self.head();
        let peers = &self.peers;
        thread::scope(|s| {
            let first = s.spawn(|| peers.install(1, head));
            let second = peers.install(2, head);
            Ok([first.join().map_err(|_| "install worker failed")??, second?])
        })
    }
}
