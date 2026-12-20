use super::{Link, Network, Packet, Result, Span, capture, encode, mkdir, ns, sha};
pub(super) use data::Path;
use qoredb::quorum::{
    Resident,
    parcel::{self, Mode, Observer, Transfer},
};
use qoredb_goals::{
    convergence::delivery as plan,
    order::{delivery as data, dispatch},
};
use qoredb_reference::{backup, local::Local};
use serde_json::{Value, json};
use std::{fmt::Write, fs, sync::Mutex};

pub(super) struct Log<'a> {
    link: &'a Link,
    path: Path,
    entries: Mutex<Vec<(u64, Transfer)>>,
}

fn hex(bytes: [u8; 32]) -> String {
    let mut value = String::with_capacity(64);
    for b in bytes {
        write!(value, "{b:02x}").expect("string write");
    }
    value
}

impl<'a> Log<'a> {
    pub(super) fn new(link: &'a Link, path: Path) -> Self {
        Self {
            link,
            path,
            entries: Mutex::new(vec![]),
        }
    }

    pub(super) fn mode(&self) -> Mode {
        if self.path == Path::Push {
            Mode::Push
        } else {
            Mode::Fetch
        }
    }

    pub(super) fn measured(self, spans: &[Span]) -> Result<Vec<data::Frame>> {
        let mut events = self
            .entries
            .into_inner()
            .map_err(|_| "transfer meter")?
            .into_iter();
        let mut frames = vec![];
        if self.path != Path::Resident {
            for span in spans.iter().filter(|s| s.count == 3) {
                let (at, t) = events
                    .find(|(at, _)| *at >= span.begin)
                    .ok_or("missing compact exchange")?;
                if at > span.end || t.retired != 7 {
                    return Err("incomplete compact exchange".into());
                }
                frames.push(data::Frame {
                    session: t.session,
                    sequence: t.sequence,
                    digest: hex(t.digest),
                    body_sha256: t.body_sha256.map(hex),
                    body_bytes: t.body_bytes as u64,
                    copied: t.copied,
                    requested: t.requested,
                    retired: t.retired,
                    before_ns: t.before_ns,
                    after_ns: t.after_ns,
                });
            }
        }
        Ok(frames)
    }
}

impl Observer for Log<'_> {
    fn requests(&self, member: u8, _: &[u8; 104]) -> bool {
        member != 2 || self.path != Path::FetchEarly
    }
    fn missed(&self, packet: &Packet) {
        // The logical oracle records the attempt; Link has no endpoint 2.
        assert!(self.link.send(2, packet).is_none());
    }
    fn record(&self, transfer: Transfer) {
        self.entries
            .lock()
            .expect("transfer meter")
            .push((ns(self.link.clock), transfer));
    }
}

pub(super) fn setup(root: &std::path::Path) -> Result<(backup::Seal, String)> {
    if parcel::BODY_LIMIT as u64 != plan::BODY_LIMIT
        || Resident::<&Link>::STACK_BYTES != dispatch::STACK
    {
        return Err("delivery reservation changed".into());
    }
    let binary = std::env::current_exe()
        .and_then(fs::read)
        .map_err(|e| e.to_string())?;
    mkdir(root)?;
    let genesis = root.join("genesis");
    let db = Local::create(&genesis, [10, 20, 30])?;
    let (config, head) = (db.config(), db.head().clone());
    drop(db);
    let seed = backup::capture(&genesis, config, &head, &root.join("seed"))?;
    Ok((seed, sha(&binary)))
}

pub(crate) fn run(root: &std::path::Path) -> Result<Value> {
    let (seed, binary_sha256) = setup(root)?;
    let samples = data::schedule()
        .into_iter()
        .enumerate()
        .map(|(i, (path, case))| capture(root, &seed, i, case, Some(path)))
        .collect::<Result<Vec<_>>>()?;
    let report = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(plan::PLAN),
        qualification: "none".into(),
        binary_sha256,
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&report)?;
    if raw.len() > 4 << 20 {
        return Err("delivery report exceeds reservation".into());
    }
    crate::save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":report.schema,"sha256":sha(&raw),"binary_sha256":report.binary_sha256,
        "plan_sha256":report.plan_sha256,"samples":report.samples.len(),"qualification":"none"}),
    )
}
