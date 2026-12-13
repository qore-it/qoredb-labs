use super::*;
use authority::{Enrollment, Mark, Update, Voter};
use std::io::{Read, Write};
use std::sync::Arc;

const ROSTER: &str = "enrollment";

#[derive(Debug, Serialize, Deserialize)]
pub struct Publication {
    pub pack: String,
    pub cost: Footprint,
    pub verified: [u64; 3],
    pub verify_us: u64,
    pub threshold: usize,
    pub waves: Vec<Round>,
    pub applied: Reads,
    pub apply_us: u64,
    pub witness_frames: u64,
    pub head: Pin,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Takeover {
    pub pack: Option<String>,
    pub interval: Interval,
    pub applied: Reads,
    pub apply_us: u64,
    pub before_frames: u64,
    pub after_frames: u64,
    pub seals: Round,
    pub head: Option<Pin>,
}

pub struct Batch {
    base: PathBuf,
    domain: String,
    mode: Authority,
    lease: Arc<File>,
    voters: Vec<Voter>,
    failed: bool,
}

impl Batch {
    pub fn create(base: &Path, mode: Authority) -> Result<Self> {
        fs::create_dir(base)?;
        let mut stores = vec![];
        for i in 0..mode.all().count_ones() {
            let store = Store::create_with_recovery(
                authority::path(base, i as usize),
                OPTIONS,
                RecoveryMode::AllocatorSnapshot,
            )?;
            stores.push(store.info()?.store_id);
        }
        let config = Enrollment {
            authority: mode,
            format: 1,
            stores,
        };
        let mut roster = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(base.join(ROSTER))?;
        roster.write_all(&encode(&config)?)?;
        roster.sync_all()?;
        File::open(base)?.sync_all()?;
        let parent = base
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        File::open(parent)?.sync_all()?;
        Self::open(base)
    }

    pub fn open(base: &Path) -> Result<Self> {
        let mut roster = File::open(base.join(ROSTER))?;
        roster.try_lock().map_err(|_| Failure::Busy)?;
        if roster.metadata()?.len() > 4096 {
            return Err(Failure::Invalid);
        }
        let mut bytes = vec![];
        roster.read_to_end(&mut bytes)?;
        let config: Enrollment = decode(&bytes)?;
        let domain = config.domain()?;
        let mut voters = vec![];
        for id in 0..config.stores.len() {
            if let Some(v) = Voter::open(base, &config, id)? {
                voters.push(v);
            }
        }
        authority::cover(&voters, config.authority)?;
        Ok(Self {
            domain,
            mode: config.authority,
            base: base.into(),
            lease: Arc::new(roster),
            voters,
            failed: false,
        })
    }

    pub fn domain(&self) -> &str {
        &self.domain
    }
    pub fn mode(&self) -> Authority {
        self.mode
    }

    fn fresh(&self) -> Result<()> {
        if self.failed
            || self.voters.iter().any(|v| !v.fresh())
            || authority::cover(&self.voters, self.mode)? != self.mode.all()
        {
            return Err(Failure::Stale);
        }
        Ok(())
    }

    pub fn prepare(&self, layout: Layout, input: &[Intent]) -> Result<Prepared> {
        self.fresh()?;
        pack::prepare(&self.base, &self.domain, layout, input)
    }

    fn frames(&self) -> Result<u64> {
        self.voters.iter().try_fold(0u64, |n, v| {
            n.checked_add(v.frames()?).ok_or(Failure::Limit)
        })
    }

    fn stage(&self, p: &Prepared) -> Result<[u64; 3]> {
        self.fresh()?;
        if p.manifest.domain != self.domain {
            return Err(Failure::Stale);
        }
        pack::copies(|i| p.manifest.verify(&File::open(pack::path(&self.base, i))?))
    }

    fn endorse(&mut self, p: &Prepared, last: u8, mask: u16) -> Result<Vec<Round>> {
        let mut waves = vec![];
        let all = self.mode.all();
        let n = p.manifest.width / self.mode.step(p.manifest.width);
        if last == 0 || last > n || mask == 0 || mask & !all != 0 {
            return Err(Failure::Invalid);
        }
        self.failed = true;
        for wave in 1..=last {
            let mark = Mark {
                manifest: p.manifest.clone(),
                wave,
                previous: if wave == 1 { 0 } else { all },
            };
            let contact = if wave == last { mask } else { all };
            waves.push(authority::write(
                &mut self.voters,
                contact,
                Update::Publish(&mark),
            )?);
        }
        Ok(waves)
    }

    /// Inject a partial delivery. No reply is authorized on this handle.
    pub fn interrupt(&mut self, prepared: Prepared, wave: u8, mask: u16) -> Result<()> {
        self.stage(&prepared)?;
        self.endorse(&prepared, wave, mask)?;
        Ok(())
    }

    pub fn publish(&mut self, p: Prepared) -> Result<(Publication, Reader)> {
        let start = Instant::now();
        let verified = self.stage(&p)?;
        let verify_us = us(start);
        let width = p.manifest.width;
        let threshold = self.mode.required(width);
        let waves = self.endorse(&p, width / self.mode.step(width), self.mode.all())?;
        let (proof, _) = authority::recover(&self.voters, self.mode)?;
        if proof.lower != width || proof.upper != width {
            return Err(Failure::Unknown);
        }
        let apply = Instant::now();
        let reader = Reader::activate(&self.base, &p.manifest, width, self.lease.clone())?;
        let head = reader.pin(width)?;
        let apply_us = us(apply);
        let report = Publication {
            pack: p.identity()?,
            cost: p.cost,
            verified,
            verify_us,
            threshold,
            waves,
            applied: reader.reads(),
            apply_us,
            witness_frames: self.frames()?,
            head,
        };
        self.failed = false;
        Ok((report, reader))
    }

    /// Persist only a subset of the recovery acknowledgements and require reopen.
    pub fn interrupt_takeover(&mut self, mask: u16) -> Result<()> {
        self.finish(Some(mask))?;
        Ok(())
    }

    pub fn takeover(&mut self) -> Result<(Takeover, Option<Reader>)> {
        self.finish(None)
    }

    fn finish(&mut self, stop: Option<u16>) -> Result<(Takeover, Option<Reader>)> {
        if self.failed {
            return Err(Failure::Unavailable);
        }
        let (interval, manifest) = authority::recover(&self.voters, self.mode)?;
        let pack = manifest.map(tag).transpose()?;
        let before_frames = self.frames()?;
        let pending = self
            .voters
            .iter()
            .filter(|v| !v.sealed())
            .fold(0, |m, v| m | v.bit());
        let mask = stop.unwrap_or(pending);
        if mask & !pending != 0 || stop.is_some() && (mask == 0 || mask == pending) {
            return Err(Failure::Invalid);
        }
        let apply = Instant::now();
        let reader = if interval.upper == 0 {
            None
        } else {
            let m = manifest.ok_or(Failure::Corrupt)?;
            Some(Reader::activate(
                &self.base,
                m,
                interval.upper,
                self.lease.clone(),
            )?)
        };
        let applied = reader.as_ref().map(Reader::reads).unwrap_or_default();
        if applied.replayed > interval.charge {
            return Err(Failure::Limit);
        }
        let head = reader.as_ref().map(|r| r.pin(interval.upper)).transpose()?;
        let apply_us = us(apply);
        self.failed = true;
        let seals = authority::write(&mut self.voters, mask, Update::Seal(interval))?;
        let after_frames = self.frames()?;
        if stop.is_none() {
            if !self.voters.iter().all(Voter::sealed) {
                return Err(Failure::Unknown);
            }
            self.failed = false;
        }
        let report = Takeover {
            pack,
            interval,
            applied,
            apply_us,
            before_frames,
            after_frames,
            seals,
            head,
        };
        Ok((report, reader))
    }
}
