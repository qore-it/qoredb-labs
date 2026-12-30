//! A verified object is data, not a current grant or a durable vote.
use super::{
    cold::{Cold, SLOTS, STRIPE},
    fixture,
    index::{Directory, Lookups, OLD, PREFIX, RECENT, Root, Scope, Target},
    tape::{Seal, Tape, Work},
};
use qoredb::BranchVersion;
use qoredb_goals::canonical::sha256_hex;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::Write,
    path::Path,
    rc::Rc,
};

type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Archive {
    pub seals: [Seal; 4],
    pub locations: [u64; 4],
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) enum Custody {
    Inline(Seal),
    Retained(Box<Archive>),
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Selection {
    pub epoch: u64,
    pub domain: String,
    pub branch: String,
    pub base: Root,
    pub custody: Custody,
    pub tail: Option<(Root, Seal)>,
}

impl Selection {
    pub fn binding(&self) -> String {
        sha256_hex(&serde_json::to_vec(self).unwrap())
    }

    pub fn stage(&self, home: &Path) -> usize {
        let bytes = serde_json::to_vec(self).unwrap();
        let mut file = File::create_new(home.join("NEXT")).unwrap();
        file.write_all(&bytes).unwrap();
        file.sync_all().unwrap();
        assert_eq!(fs::read(home.join("NEXT")).unwrap(), bytes);
        bytes.len()
    }

    pub fn install(&self, home: &Path) {
        assert_eq!(
            sha256_hex(&fs::read(home.join("NEXT")).unwrap()),
            self.binding()
        );
        fs::rename(home.join("NEXT"), home.join("ACTIVE")).unwrap();
        File::open(home).unwrap().sync_all().unwrap();
        assert_eq!(
            sha256_hex(&fs::read(home.join("ACTIVE")).unwrap()),
            self.binding()
        );
    }
}

/// Supplied by the selection and policy authorities. An observed file,
/// including one named ACTIVE, cannot create or renew this fence.
pub(super) struct Gate {
    pub scope: Scope,
    expected: String,
    epoch: u64,
    policy: u64,
    allowed: bool,
}

impl Gate {
    pub fn initial(scope: Scope, plan: &Selection) -> Self {
        Self {
            scope,
            expected: plan.binding(),
            epoch: plan.epoch,
            policy: 0,
            allowed: true,
        }
    }
    pub fn advance(&mut self, plan: &Selection) {
        assert_eq!(plan.epoch, self.epoch + 1);
        assert_eq!(plan.domain, self.scope.main.to_string());
        assert_eq!(plan.branch, self.scope.side.to_string());
        self.expected = plan.binding();
        self.epoch = plan.epoch;
    }
    pub fn permit(&mut self, allowed: bool) {
        self.policy += 1;
        self.allowed = allowed;
    }
}

#[derive(Default, Serialize)]
pub(super) struct Charges {
    pub directory: Lookups,
    pub hot: Work,
    pub cold: Work,
    pub hits: usize,
    pub misses: usize,
    pub direct_payload: usize,
    pub cold_hits: usize,
    pub cold_client_bytes: usize,
}

pub(super) struct Home {
    attachment: Rc<()>,
    selection: String,
    directory: Directory,
    pub original: Option<Tape>,
    pub archive: Option<Cold>,
    tail: Option<Tape>,
    pub acquired_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Query {
    pub side: bool,
    pub key: String,
    pub at: u64,
}

pub(super) struct Ticket {
    attachment: Rc<()>,
    selection: String,
    scope: Scope,
    policy: u64,
    query: Query,
    target: Target,
}

pub(super) struct Private {
    ticket: Ticket,
    pub bytes: Vec<u8>,
}

impl Private {
    pub fn ordinal(&self) -> usize {
        self.ticket.target.ordinal
    }
}

impl Home {
    pub fn open(home: &Path, store: &Path, gate: &Gate, mask: u8) -> Result<Self> {
        Self::attach(home, store, gate, mask, None)
    }

    pub fn attach(
        home: &Path,
        store: &Path,
        gate: &Gate,
        mask: u8,
        retained: Option<&Cold>,
    ) -> Result<Self> {
        let raw = fs::read(home.join("ACTIVE")).map_err(|e| e.to_string())?;
        let selection = sha256_hex(&raw);
        if selection != gate.expected || !gate.allowed {
            return Err("not selected".into());
        }
        let plan: Selection = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
        let domain = gate.scope.main;
        if plan.domain != domain.to_string()
            || plan.branch != gate.scope.side.to_string()
            || plan.epoch != gate.epoch
        {
            return Err("wrong scope".into());
        }
        if (plan.base.events, plan.base.decisions) != (PREFIX, 22)
            || plan
                .tail
                .as_ref()
                .is_some_and(|(r, _)| (r.events, r.decisions) != (85, 30))
        {
            return Err("wrong decision coverage".into());
        }
        let mut acquired_bytes = raw.len() as u64 + plan.base.verify_bytes();
        let directory = Directory::open(
            home,
            &plan.base,
            plan.tail.as_ref().map(|p| &p.0),
            gate.scope,
        )?;
        let (original, archive) = match plan.custody {
            Custody::Inline(s) => {
                if s.role != OLD || s.count != PREFIX {
                    return Err("wrong original".into());
                }
                acquired_bytes += s.verify_bytes();
                (Some(s.open(&home.join("base.hot"), domain.0)?), None)
            }
            Custody::Retained(a) => {
                if a.seals.iter().any(|s| s.count != PREFIX / STRIPE * SLOTS) {
                    return Err("short archive".into());
                }
                let acquired =
                    Cold::acquire(store, domain.0, &a.seals, a.locations, mask, retained)?;
                acquired_bytes += acquired.acquisition;
                (None, Some(acquired))
            }
        };
        let tail = if let Some((root, s)) = plan.tail {
            if s.role != RECENT || s.count != root.events {
                return Err("wrong recent".into());
            }
            acquired_bytes += root.verify_bytes() + s.verify_bytes();
            Some(s.open(&home.join("tail.hot"), domain.0)?)
        } else {
            None
        };
        Ok(Self {
            attachment: Rc::new(()),
            selection,
            directory,
            original,
            archive,
            tail,
            acquired_bytes,
        })
    }

    fn current(&self, gate: &Gate) -> Result<()> {
        if self.selection != gate.expected || self.directory.scope != gate.scope || !gate.allowed {
            return Err("expired or denied".into());
        }
        self.directory.check_live()
    }

    pub fn receipt(
        &self,
        gate: &Gate,
        side: bool,
        id: &str,
        w: &mut Charges,
    ) -> Result<Option<fixture::Decision>> {
        self.current(gate)?;
        self.directory.receipt(side, id, &mut w.directory)
    }

    pub fn resolve(&self, gate: &Gate, q: &Query, w: &mut Charges) -> Result<Option<Ticket>> {
        self.current(gate)?;
        let target = self
            .directory
            .resolve(q.side, &q.key, q.at, &mut w.directory)?;
        Ok(target.map(|target| Ticket {
            attachment: Rc::clone(&self.attachment),
            selection: self.selection.clone(),
            scope: gate.scope,
            policy: gate.policy,
            query: q.clone(),
            target,
        }))
    }

    pub fn fetch(&self, gate: &Gate, ticket: Ticket, w: &mut Charges) -> Result<Private> {
        self.current(gate)?;
        if !Rc::ptr_eq(&ticket.attachment, &self.attachment)
            || ticket.selection != self.selection
            || ticket.scope != gate.scope
            || ticket.policy != gate.policy
        {
            return Err("stale ticket".into());
        }
        let i = ticket.target.ordinal;
        let bytes = if i >= PREFIX {
            self.tail
                .as_ref()
                .ok_or("missing new body")?
                .read(i - PREFIX, &mut w.hot)?
        } else if let Some(hot) = &self.original {
            hot.read(i, &mut w.hot)?
        } else {
            let value = self
                .archive
                .as_ref()
                .ok_or("missing retained body")?
                .read(i, &mut w.cold)?;
            w.cold_hits += 1;
            w.cold_client_bytes += value.len();
            value
        };
        ticket.target.hydrate(&bytes)?;
        w.direct_payload += bytes.len();
        Ok(Private { ticket, bytes })
    }

    fn backing(&self, ordinal: usize) -> Result<()> {
        if ordinal >= PREFIX {
            self.tail.as_ref().ok_or("missing suffix")?.check_live()
        } else if let Some(hot) = &self.original {
            hot.check_live()
        } else {
            self.archive
                .as_ref()
                .ok_or("missing retained installation")?
                .live()
        }
    }

    pub fn finish(&self, gate: &Gate, held: &Private) -> Result<BranchVersion> {
        self.current(gate)?;
        if !Rc::ptr_eq(&held.ticket.attachment, &self.attachment)
            || held.ticket.selection != self.selection
            || held.ticket.scope != gate.scope
            || held.ticket.policy != gate.policy
        {
            return Err("expired delivery".into());
        }
        self.backing(held.ordinal())?;
        held.ticket.target.hydrate(&held.bytes)
    }

    // The old file handle is not used. Recheck permission, ask a live
    // directory for the same pin, and check the exact logical version.
    pub fn rebind(&self, gate: &Gate, held: &Private, w: &mut Charges) -> Result<BranchVersion> {
        if held.ticket.scope != gate.scope || held.ticket.policy != gate.policy {
            return Err("policy changed".into());
        }
        let fresh = self
            .resolve(gate, &held.ticket.query, w)?
            .ok_or("selection disappeared")?;
        self.backing(fresh.target.ordinal)?;
        if fresh.target != held.ticket.target {
            return Err("different version".into());
        }
        fresh.target.hydrate(&held.bytes)
    }

    pub fn point(&self, gate: &Gate, q: &Query, w: &mut Charges) -> Result<Option<BranchVersion>> {
        let Some(ticket) = self.resolve(gate, q, w)? else {
            w.misses += 1;
            return Ok(None);
        };
        let data = self.fetch(gate, ticket, w)?;
        let answer = self.finish(gate, &data)?;
        w.hits += 1;
        Ok(Some(answer))
    }
}
