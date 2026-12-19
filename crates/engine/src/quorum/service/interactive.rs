use super::*;
use branches::{Action, Document, Edit, Write};

/// Opaque server-built transcript. Reads precede the final put set.
#[derive(Debug, Clone, Serialize)]
pub struct Transaction {
    pub(in crate::quorum) input: tx::Input,
    pub(super) failed: bool,
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize)]
pub struct Span {
    pub view: View,
    pub start: u8,
    pub end: u8,
    pub select: Select,
    pub items: Vec<Document>,
}

impl Transaction {
    pub fn view(&self) -> &View {
        &self.input.base
    }
    pub fn id(&self) -> u64 {
        self.input.id
    }

    pub fn put(&mut self, key: u8, time: i64, value: &str) -> Result<()> {
        self.add(key, time, value, false)
    }

    /// Requires no earlier visible version, including a tombstone.
    pub fn insert(&mut self, key: u8, time: i64, value: &str) -> Result<()> {
        self.add(key, time, value, true)
    }

    fn add(&mut self, key: u8, time: i64, value: &str, unique: bool) -> Result<()> {
        if self.failed {
            return Err(Failure::Invalid);
        }
        self.failed = true;
        if value.len() > 512 {
            return Err(Failure::Limit);
        }
        self.input.writes.push(Write {
            key,
            time,
            edit: Edit::Put(value.into()),
        });
        if unique {
            self.input.unique.push(key);
        }
        self.input.check()?;
        self.failed = false;
        Ok(())
    }

    fn start_read(&mut self, select: Select, n: usize) -> Result<()> {
        if self.failed {
            return Err(Failure::Invalid);
        }
        self.failed = true;
        if !self.input.writes.is_empty() || !matches!(select, Select::Latest | Select::Effective(_))
        {
            return Err(Failure::Invalid);
        }
        if n == 0 || n > 16 || self.input.reads.len() + n > tx::MAX_READS {
            return Err(Failure::Limit);
        }
        Ok(())
    }
}

impl<N: Network> Leader<N> {
    pub fn begin(&self, actor: u32, branch: u32, id: u64) -> Result<Transaction> {
        if id == 0 || self.config.design != Design::Complete {
            return Err(Failure::Invalid);
        }
        let Answer::View(base) = self.read(actor, Read::View(branch, None))? else {
            return Err(Failure::Corrupt);
        };
        self.at_view(actor, branch, id, base)
    }

    /// Open up to eight already submitted requests at one confirmed view.
    /// The barrier is local to this call; each request still gets a checked read.
    pub fn begin_group(&self, actor: u32, branch: u32, ids: &[u64]) -> Result<Vec<Transaction>> {
        if ids.is_empty() || ids.len() > MAX_TAIL as usize {
            return Err(Failure::Limit);
        }
        if self.config.design != Design::Complete
            || ids
                .iter()
                .enumerate()
                .any(|(i, id)| *id == 0 || ids[..i].contains(id))
        {
            return Err(Failure::Invalid);
        }
        let voters = self.ready()?;
        let read = Call::Read(self.head.clone(), actor, Read::View(branch, None));
        let mut group: Vec<Transaction> = Vec::with_capacity(ids.len());
        for &id in ids {
            let Value::Answer(Answer::View(base)) = self.first(&voters, &read)? else {
                return Err(Failure::Corrupt);
            };
            if group.first().is_some_and(|t| t.view() != &base) {
                return Err(Failure::Corrupt);
            }
            group.push(self.at_view(actor, branch, id, base)?);
        }
        Ok(group)
    }

    fn at_view(&self, actor: u32, branch: u32, id: u64, base: View) -> Result<Transaction> {
        if base.cut.domain != self.config.domain
            || base.cut.through != self.head.slot
            || base.policy != self.head.policy
            || base.branch != branch
        {
            return Err(Failure::Corrupt);
        }
        Ok(Transaction {
            input: tx::Input {
                actor,
                id,
                base,
                reads: vec![],
                spans: vec![],
                writes: vec![],
                unique: vec![],
            },
            failed: false,
        })
    }

    pub fn point(&self, t: &mut Transaction, key: u8, select: Select) -> Result<Point> {
        t.start_read(select, 1)?;
        let point = self.observe(t, key, select)?;
        t.failed = false;
        Ok(point)
    }

    /// Complete half-open interval. Empty slots and deleted versions remain guarded.
    pub fn range(&self, t: &mut Transaction, start: u8, end: u8, select: Select) -> Result<Span> {
        let n = end.saturating_sub(start);
        t.start_read(select, usize::from(n))?;
        t.input.spans.push((t.input.reads.len() as u8, n));
        let mut items = Vec::new();
        for key in start..end {
            if let Some(doc) = self.observe(t, key, select)?.document
                && !matches!(doc.edit, Edit::Delete(_))
            {
                items.push(doc);
            }
        }
        t.failed = false;
        Ok(Span {
            view: t.input.base.clone(),
            start,
            end,
            select,
            items,
        })
    }

    fn observe(&self, t: &mut Transaction, key: u8, select: Select) -> Result<Point> {
        let input = &mut t.input;
        let call = Call::Observe(
            self.head.clone(),
            input.actor,
            input.base.clone(),
            key,
            select,
        );
        let Value::Answer(Answer::Point(p)) = self.first(&self.ready()?, &call)? else {
            return Err(Failure::Corrupt);
        };
        if p.key != key
            || p.select != select
            || p.view != input.base
            || p.document
                .as_ref()
                .is_some_and(|d| d.key != key || matches!(d.edit, Edit::Denied | Edit::Erased))
        {
            return Err(Failure::Corrupt);
        }
        input.reads.push(tx::Witness {
            key,
            select,
            seen: p.document.as_ref().map(|d| (d.id, d.time)),
        });
        Ok(p)
    }

    pub(super) fn first(&self, ids: &[u8], call: &Call) -> Result<Value> {
        for &id in ids {
            match self.exchange(id, call) {
                Err(Failure::Stale | Failure::Unavailable) => continue,
                result => return result,
            }
        }
        Err(Failure::NoQuorum)
    }

    /// Return only after the entire ordered run is learned and applied on a majority.
    pub fn certify(&mut self, mode: Mode, requests: &[Transaction]) -> Result<Batch> {
        if requests.is_empty() || requests.len() > tx::MAX_BATCH {
            return Err(Failure::Limit);
        }
        if self.config.design != Design::Complete || requests.iter().any(|t| t.failed) {
            return Err(Failure::Invalid);
        }
        let voters = self.ready()?;
        let inputs = requests.iter().map(|t| t.input.clone()).collect();
        let Value::Planned(plan) =
            self.first(&voters, &Call::Plan(self.head.clone(), mode, inputs))?
        else {
            return Err(Failure::Corrupt);
        };
        if plan.outcomes.len() != requests.len() || plan.reused.len() != requests.len() {
            return Err(Failure::Corrupt);
        }
        let mut commands = vec![];
        let mut expected = vec![];
        for ((t, result), reused) in requests.iter().zip(&plan.outcomes).zip(&plan.reused) {
            if result.receipt.store_id != self.config.domain {
                return Err(Failure::Corrupt);
            }
            if *reused {
                if result.receipt.sequence == 0 || result.receipt.sequence > self.head.slot {
                    return Err(Failure::Corrupt);
                }
                continue;
            }
            commands.push(Command {
                actor: t.input.actor,
                request: t.input.request(result.verdict),
            });
            expected.push(result.receipt);
        }
        if !commands.is_empty() {
            let chosen = self.propose_run(&voters, commands)?;
            if chosen != expected {
                self.uncertain = true;
                return Err(Failure::Corrupt);
            }
        }
        Ok(plan)
    }

    pub(super) fn adopt(&mut self, from: u8, eligible: &[u8], a: Accepted) -> Result<()> {
        if let Some(prefix) = a.prefix {
            let Value::Run(commands) = self.exchange(from, &Call::RecoverRun(a.next.clone()))?
            else {
                return Err(Failure::Corrupt);
            };
            let positions = advance(&self.head, &commands)?;
            if positions.split_last() != Some((&a.next, prefix.as_slice())) {
                return Err(Failure::Corrupt);
            }
            self.propose_run(eligible, commands)?;
        } else {
            let Value::Pending(cmd) = self.exchange(from, &Call::Fetch(a.next.slot))? else {
                return Err(Failure::Corrupt);
            };
            if self.head.advance(&cmd)? != a.next {
                return Err(Failure::Corrupt);
            }
            self.propose(eligible, &cmd)?;
        }
        Ok(())
    }

    pub(super) fn propose_run(
        &mut self,
        ids: &[u8],
        commands: Vec<Command>,
    ) -> Result<Vec<Receipt>> {
        let heads = advance(&self.head, &commands)?;
        let next = heads.last().ok_or(Failure::Invalid)?.clone();
        let receipts = commands
            .iter()
            .zip(&heads)
            .map(|(c, h)| {
                let Action::Checked(proof) = &c.request.action else {
                    return Err(Failure::Invalid);
                };
                let events = if proof.verdict == Verdict::Committed {
                    proof.input.writes.len() as u16
                } else {
                    0
                };
                Ok(Receipt {
                    store_id: self.config.domain,
                    sequence: h.slot,
                    events,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        self.close_run(
            ids,
            Call::StageRun(self.head.clone(), commands),
            next,
            receipts,
        )
    }

    pub(super) fn close_run(
        &mut self,
        ids: &[u8],
        proposal: Call,
        next: Head,
        receipts: Vec<Receipt>,
    ) -> Result<Vec<Receipt>> {
        self.uncertain = true;
        let votes = self.round(ids, proposal).map_err(|_| Failure::Unknown)?;
        let mut voted = vec![];
        for (id, v) in votes {
            if !matches!(v,Value::Voted(h) if h==next) {
                return Err(Failure::Unknown);
            }
            voted.push(id);
        }
        self.apply_run(&voted, next, receipts)
    }

    pub(super) fn apply_run(
        &mut self,
        voted: &[u8],
        next: Head,
        receipts: Vec<Receipt>,
    ) -> Result<Vec<Receipt>> {
        self.network.boundary(Boundary::Accepted);
        let closed = self
            .round(voted, Call::LearnRun(next.clone(), [voted[0], voted[1]]))
            .map_err(|_| Failure::Unknown)?;
        for (_, v) in closed {
            if !matches!(v,Value::Closed(h,rs) if h==next && rs==receipts) {
                return Err(Failure::Unknown);
            }
        }
        self.head = next;
        self.uncertain = false;
        self.network.boundary(Boundary::Applied);
        Ok(receipts)
    }

    pub(super) fn catch_run(&self, id: u8, donor: u8, first: Record) -> Result<()> {
        let mut end = first.prior.advance(&first.command)?;
        let mut rows = vec![first];
        while end.slot < self.head.slot {
            let Value::Record(r) = self.exchange(donor, &Call::Fetch(end.slot + 1))? else {
                return Err(Failure::Corrupt);
            };
            if r.prior != end {
                return Err(Failure::Corrupt);
            }
            end = end.advance(&r.command)?;
            rows.push(r);
        }
        if end != self.head {
            return Err(Failure::Corrupt);
        }
        let Value::Closed(h, _) = self.exchange(id, &Call::CatchRun(end, rows))? else {
            return Err(Failure::Corrupt);
        };
        if h != self.head {
            return Err(Failure::Corrupt);
        }
        Ok(())
    }
}

pub(super) fn advance(prior: &Head, commands: &[Command]) -> Result<Vec<Head>> {
    if commands.is_empty() || commands.len() as u64 > MAX_TAIL {
        return Err(Failure::Invalid);
    }
    let mut previous = prior.clone();
    commands
        .iter()
        .map(|c| {
            previous = previous.advance(c)?;
            Ok(previous.clone())
        })
        .collect()
}
