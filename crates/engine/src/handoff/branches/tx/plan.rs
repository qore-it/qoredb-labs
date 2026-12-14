//! Ordered validation of a small cohort against one pinned frontier.
use std::collections::btree_map::Entry;
use std::thread;

use super::*;

/// What a point read returns at a serialization point: absence or one version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Observed {
    Absent,
    Version(VersionId, i64),
}

impl Observed {
    fn of(point: &Point) -> Self {
        point
            .document
            .as_ref()
            .map_or(Self::Absent, |doc| Self::Version(doc.id, doc.time))
    }

    fn tuple(self) -> Option<(VersionId, i64)> {
        match self {
            Self::Absent => None,
            Self::Version(id, time) => Some((id, time)),
        }
    }
}

/// A write accepted earlier in this cohort; its version exists only in the decision.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Sentry {
    key: u8,
    time: i64,
    slot: u64,
}

/// Shared probe identity: branch, key and effective-time bound.
type Probe = (u32, u8, Option<i64>);

fn probe(branch: u32, key: u8, select: Select) -> Result<Probe> {
    let at = match select {
        Select::Latest => None,
        Select::Effective(at) => Some(at),
        _ => return Err(Error::Invalid),
    };
    Ok((branch, key, at))
}

/// A same-time correction wins by its later recorded position.
fn witness_changed(witness: &Witness, current: Observed, earlier: &[Sentry]) -> bool {
    if current.tuple() != witness.seen {
        return true;
    }
    match (witness.select, current) {
        (Select::Latest, _) => earlier.iter().any(|s| s.key == witness.key),
        (Select::Effective(at), Observed::Absent) => {
            earlier.iter().any(|s| s.key == witness.key && s.time <= at)
        }
        (Select::Effective(at), Observed::Version(id, time)) => earlier.iter().any(|s| {
            s.key == witness.key && s.time <= at && (s.time, s.slot) > (time, id.transaction)
        }),
        // `check()` restricts witnesses to Latest and Effective.
        _ => true,
    }
}

fn unique_used(key: u8, current: Observed, earlier: &[Sentry]) -> bool {
    current != Observed::Absent || earlier.iter().any(|s| s.key == key)
}

fn decide(input: &Input, reads: &[Observed], unique: &[Observed], earlier: &[Sentry]) -> Verdict {
    if input
        .reads
        .iter()
        .zip(reads)
        .any(|(witness, current)| witness_changed(witness, *current, earlier))
    {
        return Verdict::Conflict;
    }
    if input
        .unique
        .iter()
        .zip(unique)
        .any(|(&key, current)| unique_used(key, *current, earlier))
    {
        return Verdict::Exists;
    }
    if input.writes.is_empty() {
        Verdict::ReadOnly
    } else {
        Verdict::Committed
    }
}

/// A conservative dependency: an earlier write reaches a later read or uniqueness test.
fn relies(earlier: &Input, later: &Input) -> bool {
    earlier.base.branch == later.base.branch
        && earlier.writes.iter().any(|write| {
            later.reads.iter().any(|read| read.key == write.key)
                || later.unique.contains(&write.key)
        })
}

fn receipt_for(pin: &Pin, slot: u64, verdict: Verdict, writes: usize) -> Receipt {
    Receipt {
        store_id: pin.domain,
        sequence: slot,
        events: if verdict == Verdict::Committed {
            writes as u16
        } else {
            0
        },
    }
}

struct Traces {
    reads: Vec<Vec<Observed>>,
    unique: Vec<Vec<Observed>>,
}

struct Cohort<'a> {
    inputs: &'a [Input],
    views: &'a BTreeMap<u32, View>,
    pin: &'a Pin,
    fresh: &'a [(usize, u64)],
}

impl Cohort<'_> {
    fn view(&self, input: &Input) -> Result<&View> {
        self.views.get(&input.base.branch).ok_or(Error::Gap)
    }
}

/// Shares one pinned probe per distinct `(branch, key, select)`.
struct Probes<'a, T> {
    db: &'a mut BranchStore<T>,
    cache: BTreeMap<Probe, Observed>,
    work: &'a mut ValidationWork,
}

impl<T: Transport> Probes<'_, T> {
    fn at(&mut self, actor: u32, view: &View, key: u8, select: Select) -> Result<Observed> {
        let probe = probe(view.branch, key, select)?;
        if let Some(found) = self.cache.get(&probe) {
            self.work.hits += 1;
            return Ok(*found);
        }
        self.work.probes += 1;
        let observed = Observed::of(&self.db.tx_point(actor, view, key, select)?);
        self.cache.insert(probe, observed);
        Ok(observed)
    }
}

fn gather<T: Transport>(
    db: &mut BranchStore<T>,
    cohort: &Cohort<'_>,
    work: &mut ValidationWork,
) -> Result<Traces> {
    let count = cohort.inputs.len();
    let mut traces = Traces {
        reads: vec![Vec::new(); count],
        unique: vec![Vec::new(); count],
    };
    let mut probes = Probes {
        db,
        cache: BTreeMap::new(),
        work,
    };
    for &(index, _) in cohort.fresh {
        let input = &cohort.inputs[index];
        let view = cohort.view(input)?;
        for witness in &input.reads {
            let seen = probes.at(input.actor, view, witness.key, witness.select)?;
            traces.reads[index].push(seen);
        }
        for &key in &input.unique {
            let seen = probes.at(input.actor, view, key, Select::Latest)?;
            traces.unique[index].push(seen);
        }
    }
    Ok(traces)
}

/// Committed decisions in this cohort, tagged with their input position.
#[derive(Default)]
struct Accepted {
    sentries: Vec<(usize, u32, Sentry)>,
}

impl Accepted {
    /// Versions a decision at `index` may observe, never a later input.
    fn before(&self, index: usize, branch: u32) -> Vec<Sentry> {
        self.sentries
            .iter()
            .filter(|(at, b, _)| *at < index && *b == branch)
            .map(|&(_, _, sentry)| sentry)
            .collect()
    }

    fn add(&mut self, index: usize, input: &Input, slot: u64) {
        self.sentries.extend(input.writes.iter().map(|write| {
            let sentry = Sentry {
                key: write.key,
                time: write.time,
                slot,
            };
            (index, input.base.branch, sentry)
        }));
    }
}

/// Conservative write-to-read edges reaching one cohort position from earlier ones.
fn dependency(cohort: &Cohort<'_>, position: usize) -> u64 {
    let index = cohort.fresh[position].0;
    cohort.fresh[..position]
        .iter()
        .filter(|&&(prior, _)| relies(&cohort.inputs[prior], &cohort.inputs[index]))
        .count() as u64
}

/// Writes the decision into the batch and keeps accepted versions for later reads.
struct Emit<'a> {
    outcomes: &'a mut [Option<Decision>],
    pin: &'a Pin,
    accepted: Accepted,
}

impl<'a> Emit<'a> {
    fn new(outcomes: &'a mut [Option<Decision>], pin: &'a Pin) -> Self {
        Self {
            outcomes,
            pin,
            accepted: Accepted::default(),
        }
    }

    fn record(&mut self, index: usize, slot: u64, input: &Input, verdict: Verdict) {
        let receipt = receipt_for(self.pin, slot, verdict, input.writes.len());
        self.outcomes[index] = Some(Decision { receipt, verdict });
        if verdict == Verdict::Committed {
            self.accepted.add(index, input, slot);
        }
    }
}

fn serial<T: Transport>(
    db: &mut BranchStore<T>,
    cohort: &Cohort<'_>,
    outcomes: &mut [Option<Decision>],
    work: &mut ValidationWork,
) -> Result<()> {
    let mut emit = Emit::new(outcomes, cohort.pin);
    for (position, &(index, slot)) in cohort.fresh.iter().enumerate() {
        let input = &cohort.inputs[index];
        let view = cohort.view(input)?;
        let mut reads = Vec::with_capacity(input.reads.len());
        for witness in &input.reads {
            work.probes += 1;
            reads.push(Observed::of(&db.tx_point(
                input.actor,
                view,
                witness.key,
                witness.select,
            )?));
        }
        let mut unique = Vec::with_capacity(input.unique.len());
        for &key in &input.unique {
            work.probes += 1;
            unique.push(Observed::of(&db.tx_point(
                input.actor,
                view,
                key,
                Select::Latest,
            )?));
        }
        work.edges += dependency(cohort, position);
        let verdict = decide(
            input,
            &reads,
            &unique,
            &emit.accepted.before(index, input.base.branch),
        );
        emit.record(index, slot, input, verdict);
    }
    Ok(())
}

fn ordered<T: Transport>(
    db: &mut BranchStore<T>,
    cohort: &Cohort<'_>,
    outcomes: &mut [Option<Decision>],
    work: &mut ValidationWork,
) -> Result<()> {
    let traces = gather(db, cohort, work)?;
    let mut emit = Emit::new(outcomes, cohort.pin);
    for (position, &(index, slot)) in cohort.fresh.iter().enumerate() {
        let input = &cohort.inputs[index];
        work.edges += dependency(cohort, position);
        let verdict = decide(
            input,
            &traces.reads[index],
            &traces.unique[index],
            &emit.accepted.before(index, input.base.branch),
        );
        emit.record(index, slot, input, verdict);
    }
    Ok(())
}

type Judged = Vec<(usize, u64, Verdict)>;

/// One dependency level: no shared write/read edge, so judge it concurrently.
fn run_level(
    group: &[(usize, u64)],
    inputs: &[Input],
    traces: &Traces,
    accepted: &Accepted,
) -> Result<(Judged, u64)> {
    let evaluate = |slice: &[(usize, u64)]| -> Judged {
        slice
            .iter()
            .map(|&(i, slot)| {
                let earlier = accepted.before(i, inputs[i].base.branch);
                let verdict = decide(&inputs[i], &traces.reads[i], &traces.unique[i], &earlier);
                (i, slot, verdict)
            })
            .collect()
    };
    if group.len() <= 1 {
        return Ok((evaluate(group), group.len() as u64));
    }
    let workers = thread::available_parallelism()
        .map_or(1, |count| count.get())
        .min(group.len());
    if workers <= 1 {
        return Ok((evaluate(group), 1));
    }
    let share = group.len().div_ceil(workers);
    let mut joined = Vec::new();
    thread::scope(|scope| {
        let handles: Vec<_> = group
            .chunks(share)
            .map(|part| scope.spawn(move || evaluate(part)))
            .collect();
        for handle in handles {
            joined.push(handle.join());
        }
    });
    let mut found = Vec::with_capacity(group.len());
    for result in joined {
        found.extend(result.map_err(|_| Error::Gap)?);
    }
    found.sort_by_key(|(index, _, _)| *index);
    Ok((found, group.len().div_ceil(share) as u64))
}

fn parallel<T: Transport>(
    db: &mut BranchStore<T>,
    cohort: &Cohort<'_>,
    outcomes: &mut [Option<Decision>],
    work: &mut ValidationWork,
) -> Result<()> {
    let traces = gather(db, cohort, work)?;
    if cohort.fresh.is_empty() {
        return Ok(());
    }
    let mut level = vec![0usize; cohort.inputs.len()];
    let mut depth = 0usize;
    for (position, &(index, _)) in cohort.fresh.iter().enumerate() {
        for &(prior, _) in &cohort.fresh[..position] {
            if relies(&cohort.inputs[prior], &cohort.inputs[index]) {
                level[index] = level[index].max(level[prior] + 1);
            }
        }
        work.edges += dependency(cohort, position);
        depth = depth.max(level[index]);
    }
    work.levels = (depth + 1) as u64;
    let mut emit = Emit::new(outcomes, cohort.pin);
    for at in 0..=depth {
        let group: Vec<(usize, u64)> = cohort
            .fresh
            .iter()
            .copied()
            .filter(|&(index, _)| level[index] == at)
            .collect();
        let (found, workers) = run_level(&group, cohort.inputs, &traces, &emit.accepted)?;
        work.workers = work.workers.max(workers);
        for (index, slot, verdict) in found {
            emit.record(index, slot, &cohort.inputs[index], verdict);
        }
    }
    Ok(())
}

impl<T: Transport> BranchStore<T> {
    /// Decide one cohort against a single pinned frontier without publishing.
    /// A replay keeps its receipt; every other attempt takes the next position.
    pub(crate) fn plan(&mut self, mode: Mode, requests: &[Input]) -> Result<Batch> {
        if requests.is_empty() || requests.len() > MAX_BATCH {
            return Err(Error::Limit);
        }
        self.plan_checked(mode, requests)
    }

    pub(crate) fn plan_window(&mut self, requests: &[Input]) -> Result<Batch> {
        if requests.is_empty() || requests.len() as u64 > crate::handoff::MAX_REPLAY {
            return Err(Error::Limit);
        }
        self.plan_checked(Mode::Ordered, requests)
    }

    fn plan_checked(&mut self, mode: Mode, requests: &[Input]) -> Result<Batch> {
        let mut ids = BTreeSet::new();
        for input in requests {
            input.check()?;
            if !ids.insert(input.id) {
                return Err(Error::Invalid);
            }
        }
        let pin = self.publisher.pin();
        let mut next = pin.through.checked_add(1).ok_or(Error::Limit)?;
        let mut outcomes: Vec<Option<Decision>> = vec![None; requests.len()];
        let mut reused = vec![false; requests.len()];
        let mut fresh = Vec::new();
        for (index, input) in requests.iter().enumerate() {
            if let Some(decision) = self.retry_decision(input)? {
                outcomes[index] = Some(decision);
                reused[index] = true;
                continue;
            }
            if input.base.policy != self.policy.revision {
                outcomes[index] = Some(Decision {
                    receipt: receipt_for(&pin, next, Verdict::Policy, 0),
                    verdict: Verdict::Policy,
                });
                next = next.checked_add(1).ok_or(Error::Limit)?;
                continue;
            }
            for write in &input.writes {
                if self.policy.erased.contains(&write.key) {
                    return Err(Error::Erased);
                }
                if self.policy.denied.contains(&write.key) {
                    return Err(Error::Forbidden);
                }
            }
            fresh.push((index, next));
            next = next.checked_add(1).ok_or(Error::Limit)?;
        }
        let mut views = BTreeMap::new();
        for &(index, _) in &fresh {
            let input = &requests[index];
            let branch = input.base.branch;
            if let Entry::Vacant(empty) = views.entry(branch) {
                let view = self.view(input.actor, branch, None)?;
                empty.insert(view);
            }
        }
        let cohort = Cohort {
            inputs: requests,
            views: &views,
            pin: &pin,
            fresh: &fresh,
        };
        let mut work = ValidationWork::default();
        match mode {
            Mode::Serial => serial(self, &cohort, &mut outcomes, &mut work)?,
            Mode::Ordered => ordered(self, &cohort, &mut outcomes, &mut work)?,
            Mode::Parallel => parallel(self, &cohort, &mut outcomes, &mut work)?,
        }
        let outcomes = outcomes
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or(Error::Gap)?;
        self.validation_probes = self.validation_probes.saturating_add(work.probes);
        Ok(Batch {
            outcomes,
            reused,
            work,
        })
    }
}

#[cfg(test)]
mod tests;
