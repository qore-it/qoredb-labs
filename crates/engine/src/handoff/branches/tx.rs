//! A read transcript is built by the serving session, not declared by the client.

use super::*;

mod plan;
mod receipt;
pub(crate) use plan::{Permit, Survey};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum Recheck {
    Full,
    Probe,
    Delta,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CheckWork {
    pub reused: bool,
    pub positions: u64,
    pub writes: u64,
    pub touched: u64,
    pub changed: u64,
    pub rereads: u64,
    pub bindings: u64,
}

pub(crate) const MAX_READS: usize = 32;
pub(crate) const MAX_BATCH: usize = 4;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Mode {
    Serial,
    Ordered,
    Parallel,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum Verdict {
    Committed,
    ReadOnly,
    Conflict,
    Exists,
    Policy,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub receipt: Receipt,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct ValidationWork {
    pub probes: u64,
    pub hits: u64,
    pub edges: u64,
    pub levels: u64,
    pub workers: u64,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub outcomes: Vec<Decision>,
    pub reused: Vec<bool>,
    pub work: ValidationWork,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Witness {
    pub(crate) key: u8,
    pub(crate) select: Select,
    pub(crate) seen: Option<(VersionId, i64)>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Input {
    pub(crate) actor: u32,
    pub(crate) id: u64,
    pub(crate) base: View,
    pub(crate) reads: Vec<Witness>,
    pub(crate) spans: Vec<(u8, u8)>,
    pub(crate) writes: Vec<Write>,
    pub(crate) unique: Vec<u8>,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct Certified {
    pub(crate) input: Input,
    pub(crate) verdict: Verdict,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) linked: bool,
}

impl Input {
    pub(crate) fn check(&self) -> Result<()> {
        if self.reads.len() > MAX_READS || self.writes.len() > 4 {
            return Err(Error::Limit);
        }
        if self.id == 0
            || self.base.cut.epoch != 1
            || self.base.cut.through != self.base.cut.group
            || self.reads.iter().any(|r| {
                r.key == MARKER
                    || !matches!(r.select, Select::Latest | Select::Effective(_))
                    || r.seen.is_some_and(|(v, t)| {
                        v.transaction == 0
                            || v.transaction > self.base.cut.through
                            || matches!(r.select,Select::Effective(at) if t>at)
                    })
            })
        {
            return Err(Error::Invalid);
        }
        let mut end = 0;
        for &(start, width) in &self.spans {
            let start = usize::from(start);
            if start < end || !(1..=16).contains(&width) {
                return Err(Error::Invalid);
            }
            end = start + usize::from(width);
            let keys = self.reads.get(start..end).ok_or(Error::Invalid)?;
            if keys
                .windows(2)
                .any(|p| p[0].key.checked_add(1) != Some(p[1].key) || p[0].select != p[1].select)
            {
                return Err(Error::Invalid);
            }
        }
        let mut keys = BTreeSet::new();
        for write in &self.writes {
            if write.key == MARKER
                || !keys.insert(write.key)
                || !matches!(&write.edit,Edit::Put(s) if s.len()<=512)
            {
                return Err(Error::Invalid);
            }
        }
        if !self.unique.iter().all(|k| keys.remove(k)) {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub(crate) fn request(&self, verdict: Verdict) -> Request {
        self.command_request(verdict, false)
    }

    pub(crate) fn command_request(&self, verdict: Verdict, linked: bool) -> Request {
        Request {
            id: self.id,
            base: self.base.clone(),
            action: Action::Checked(Box::new(Certified {
                input: self.clone(),
                verdict,
                linked,
            })),
        }
    }
}

impl<T: Transport> BranchStore<T> {
    pub(crate) fn tx_point(
        &mut self,
        actor: u32,
        view: &View,
        key: u8,
        select: Select,
    ) -> Result<Point> {
        self.authorize(actor, view)?;
        if self.policy.erased.contains(&key) {
            return Err(Error::Erased);
        }
        if self.policy.denied.contains(&key) {
            return Err(Error::Forbidden);
        }
        if !matches!(select, Select::Latest | Select::Effective(_)) {
            return Err(Error::Invalid);
        }
        self.point(actor, view, key, select)
    }
}
