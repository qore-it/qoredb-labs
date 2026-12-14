use super::*;
use crate::handoff::{Fault, suffix::Tail};
use std::thread;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PublicationWork {
    pub runs: u64,
    pub positions: u64,
    pub catalog_commits: u64,
    pub owner_commits: u64,
    pub install_us: u64,
    pub catalog_us: u64,
    pub owners_us: u64,
    pub wait_us: u64,
    pub build_us: u64,
    pub learn_us: u64,
    pub hits: u64,
    pub examined: u64,
    pub peak: u64,
    pub peak_bytes: u64,
}

fn micros(start: Instant) -> u64 {
    start.elapsed().as_micros().try_into().unwrap_or(u64::MAX)
}

impl<T: Transport> BranchStore<T> {
    pub(crate) fn position(&mut self, actor: u32, branch: u32, through: u64) -> Result<View> {
        let mut cut = self.publisher.pin();
        if through > cut.through {
            return Err(Error::Stale);
        }
        cut.checkpoint = through.checked_add(2).ok_or(Error::Limit)?;
        let s: State = self
            .publisher
            .at(&cut, ROOT, Selector::Latest)?
            .ok_or(Error::Gap)?;
        if s.pin.group != through
            || s.pin.through != through
            || s.pin.checkpoint != cut.checkpoint
            || s.profile.as_deref() != Some(REPLICATED)
        {
            return Err(Error::Gap);
        }
        self.view(actor, branch, Some(s.pin))
    }

    pub(crate) fn buffer_publications(&mut self) -> Result<()> {
        let p = &mut self.publisher;
        let base = p.catalog.pin(None).map_err(Fault::from)?;
        if p.tail.is_some()
            || p.state.profile.as_deref() != Some(REPLICATED)
            || p.state.arm != Design::Batch
            || p.state.pin.epoch != 1
            || base.store_id != p.state.pin.domain
            || base.sequence != p.state.pin.checkpoint
        {
            return Err(Error::Stale);
        }
        p.tail = Some(Tail::new(base));
        Ok(())
    }

    pub(crate) fn pending(&self) -> u64 {
        self.publisher
            .tail
            .as_ref()
            .map_or(0, |t| t.rows.len() as u64)
    }

    pub(crate) fn finish_buffering(&mut self) -> Result<()> {
        if self.pending() != 0 || self.publisher.tail.is_none() {
            return Err(Error::Gap);
        }
        self.publisher.tail = None;
        Ok(())
    }

    pub(crate) fn publication_work(&self, mut totals: PublicationWork) -> Result<PublicationWork> {
        if let Some(t) = &self.publisher.tail {
            totals.hits += t.hits;
            totals.examined += t.examined;
            totals.peak = totals.peak.max(t.rows.len() as u64);
            if !t.rows.is_empty() {
                let bytes = encode(&(&t.rows, &t.objects))?.len() as u64;
                totals.peak_bytes = totals.peak_bytes.max(bytes);
            }
        }
        Ok(totals)
    }

    pub(crate) fn install(
        &mut self,
        grouped: bool,
        totals: &mut PublicationWork,
        stage: impl Fn(&T, usize, &[String]) -> std::result::Result<bool, Fault> + Sync,
        mut checkpoint: impl FnMut(usize) -> crate::Result<()>,
    ) -> Result<()> {
        if self.pending() == 0 {
            return Ok(());
        }
        let start = Instant::now();
        let mut next = self.publication_work(*totals)?;
        let p = &mut self.publisher;
        let t = p.tail.as_ref().ok_or(Error::Gap)?;
        let through = p.state.pin.checkpoint;
        if t.base.sequence.checked_add(t.rows.len() as u64) != Some(through) {
            return Err(Error::Gap);
        }
        let transport = &p.transport;
        let cost: crate::commit::SeriesCost = thread::scope(|scope| {
            let mut handles = vec![];
            for (lane, objects) in t.objects.iter().enumerate() {
                if objects.is_empty() {
                    continue;
                }
                let f = &stage;
                handles.push(scope.spawn(move || {
                    let begin = Instant::now();
                    let committed = f(transport, lane, objects)?;
                    Ok::<_, Fault>((committed, micros(begin)))
                }));
            }
            let mut owner_error = None;
            let cost = p.catalog.publish_series(t.base, &t.rows, grouped, |index| {
                let waiting = Instant::now();
                for job in handles.drain(..) {
                    match job.join().unwrap_or(Err(Fault::Unavailable)) {
                        Ok((changed, elapsed)) => {
                            next.owner_commits += u64::from(changed);
                            next.owners_us += elapsed;
                        }
                        Err(e) => owner_error = Some(e),
                    }
                }
                next.wait_us += micros(waiting);
                if owner_error.is_some() {
                    return Err(crate::Error::Invalid("serving fragment stage failed"));
                }
                checkpoint(index)
            });
            if let Some(e) = owner_error {
                return Err(e);
            }
            cost.map_err(Fault::from)
        })?;
        let sealed = p.catalog.pin(None).map_err(Fault::from)?;
        if sealed.sequence != through || sealed.store_id != t.base.store_id {
            return Err(Error::Gap);
        }
        next.runs += 1;
        next.positions += t.rows.len() as u64;
        next.catalog_commits += cost.commits;
        next.catalog_us += cost.commit_us;
        next.install_us += micros(start);
        p.tail = Some(Tail::new(sealed));
        *totals = next;
        Ok(())
    }
}
