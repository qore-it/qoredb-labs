//! File-backed state-at service; the oracle and feed are not query inputs.
use crate::{R, directory, model, store};
use qoredb_goals::{
    canonical::sha256_hex,
    edge::{self, canopy::WIDTH, temporal::open},
    temporal::{self, Fact},
    weave::{self, BAND, KEYS, PAGE},
};
use serde::Serialize;
use std::{fs::File, os::unix::fs::FileExt, path::Path};

#[derive(Default, Serialize)]
pub struct Io {
    pub directory_reads: u64,
    pub data_reads: u64,
    pub data_bytes: u64,
    pub replay_reads: u64,
    pub page_bytes: u64,
    pub resident_work: u64,
}

#[derive(Default, Serialize)]
pub struct Cell {
    pub shape: String,
    pub layout: String,
    pub directory_bytes: usize,
    pub directory_pages: usize,
    pub entry_bytes: Vec<usize>,
    pub entry_total: usize,
    pub requests: usize,
    pub live: usize,
    pub deleted: usize,
    pub absent: usize,
    pub cold: Io,
    pub preloaded: Io,
    pub answers: String,
}

pub struct Records {
    pub root: [u8; 32],
    pub id: [u8; 32],
    pub data: File,
    pub feed: File,
    pub digests: Vec<String>,
}

pub struct Environment {
    pub feeds: Vec<model::Feed>,
    pub sources: Vec<Vec<Records>>,
    pub pin: Grant,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Grant {
    pub pin: [u8; 32],
    pub epoch: u64,
    pub mask: u8,
    pub purged: Option<u64>,
}

impl Grant {
    pub fn permits(self, branch: usize) -> bool {
        branch < 4 && self.mask >> branch & 1 != 0
    }
}

impl Environment {
    pub fn load(dir: &Path, shapes: &[&str], manifest: &serde_json::Value) -> R<Self> {
        let mut feeds = vec![];
        let mut sources = vec![];
        let (generation, pin) = store::current(dir)?;
        let pin = Grant {
            pin: store::hex32(&pin)?,
            epoch: generation,
            mask: 15,
            purged: None,
        };
        for &shape in shapes {
            let mut replay = model::Feed { runs: vec![] };
            let mut records = vec![];
            for run in 0..model::RUNS {
                let path = store::feed_path(dir, shape, run);
                let raw = store::read(&path)?;
                replay.runs.push(model::decode(&raw)?);
                let row = manifest["runs"]
                    .as_array()
                    .and_then(|v| v.iter().find(|r| r["shape"] == shape && r["run"] == run))
                    .ok_or("missing committed run")?;
                let root = store::hex32(row["root"].as_str().ok_or("missing root")?)?;
                let id = store::hex32(row["id"].as_str().ok_or("missing id")?)?;
                if store::read(&store::side_path(dir, shape, run, "root"))? != root
                    || store::read(&store::side_path(dir, shape, run, "id"))? != id
                    || row["feed_sha256"] != sha256_hex(&raw)
                {
                    return Err("unbound feed".into());
                }
                records.push(Records {
                    root,
                    id,
                    data: File::open(store::records_path(dir, shape, run))
                        .map_err(|e| e.to_string())?,
                    feed: File::open(path).map_err(|e| e.to_string())?,
                    digests: raw.chunks(PAGE).map(sha256_hex).collect(),
                });
            }
            feeds.push(replay);
            sources.push(records);
        }
        Ok(Self {
            feeds,
            sources,
            pin,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Query {
    pub key: usize,
    pub branch: usize,
    pub cut: usize,
    pub bound: i64,
    pub cold: bool,
}

#[derive(Debug, PartialEq)]
pub enum Response {
    Denied,
    NotRetained,
    Absent,
    Deleted(Fact),
    Live(Fact, Vec<u8>),
}

pub struct Service<'a> {
    pub files: &'a [Records],
    pub map: &'a directory::Reader,
    pub layout: &'a str,
    pub authority: Grant,
}

impl Service<'_> {
    pub fn point(&self, q: Query, pin: Grant, current: Grant, io: &mut Io) -> R<Response> {
        if !pin.permits(q.branch) || pin != self.authority {
            return Ok(Response::Denied);
        }
        if q.key >= KEYS {
            return Err("unknown path".into());
        }
        let index = q.key * 4 + q.branch;
        let entry = self.map.entry(index, q.cold)?;
        let bands = usize::from(self.map.pointers[index].bands);
        let routed = if !q.cold && matches!(self.layout, "Order" | "Pruned") {
            if q.cut > bands * BAND {
                return Err("uncovered cut".into());
            }
            let mut meter = weave::Probe::default();
            let hit = meter.seek(&entry, q.cut, q.bound);
            io.resident_work += 8 * meter.nodes as u64;
            hit
        } else {
            if q.cold {
                io.directory_reads += 1;
            } else {
                io.resident_work += entry.len() as u64;
            }
            weave::route(self.layout, bands, &entry, q.cut, q.bound)?
        };
        let Some(position) = routed else {
            return Ok(if pin == current {
                Response::Absent
            } else {
                Response::Denied
            });
        };
        let (run, band, _) = weave::location(q.branch, position);
        let rec = self.files.get(run).ok_or("no coverage for run")?;
        let ordinal = KEYS * band + q.key;
        let mut raw = [0u8; WIDTH];
        rec.data
            .read_exact_at(&mut raw, ((ordinal * edge::PAGES + 1) * WIDTH) as u64)
            .map_err(|e| e.to_string())?;
        io.data_reads += 1;
        io.data_bytes += WIDTH as u64;
        let opened = open(&raw, &rec.root, &rec.id, ordinal, 1)?;
        if opened
            .facts
            .iter()
            .any(|f| f.key as usize != q.key + 1 || f.band as usize != band)
        {
            return Err("crossed key or branch".into());
        }
        let base = (position - 1) / BAND * BAND;
        let selected = opened
            .facts
            .iter()
            .filter(|v| base + v.slot() < q.cut && v.effective <= q.bound)
            .max_by_key(|v| (v.effective, v.slot()))
            .copied()
            .ok_or("no winner in the selected band")?;
        if matches!(self.layout, "Ticks" | "Order") && base + selected.slot() + 1 != position {
            return Err("wrong exact slot".into());
        }
        if current != pin {
            return Ok(Response::Denied);
        }
        if current.purged == Some(selected.version) {
            return Ok(Response::NotRetained);
        }
        if selected.deleted {
            return Ok(Response::Deleted(selected));
        }
        let payload = opened.payload(selected)?;
        io.page_bytes += payload.len() as u64;
        Ok(Response::Live(selected, payload))
    }
}

pub fn cell(
    env: &Environment,
    si: usize,
    layout: &str,
    dir: &directory::Reader,
    shape: &str,
) -> R<Cell> {
    let service = Service {
        files: &env.sources[si],
        map: dir,
        layout,
        authority: env.pin,
    };
    let feed = &env.feeds[si];
    let mut stats = Cell {
        shape: shape.into(),
        layout: layout.into(),
        directory_bytes: dir.physical,
        directory_pages: dir.physical / PAGE,
        entry_total: dir.sizes.iter().sum(),
        entry_bytes: dir.sizes.clone(),
        ..Cell::default()
    };
    let mut answers = vec![];
    for key in 0..KEYS {
        let mut pages = vec![];
        for run in 0..model::RUNS {
            for band in 0..4 {
                let family = temporal::source(store::family(run), key, band)?;
                for slot in 0..BAND {
                    pages.push(family.page(slot, 1).to_vec());
                }
            }
        }
        for branch in 0..4 {
            let events = feed.path(key, branch);
            let bounds = model::bounds(&events);
            for cut in 0..=events.len() {
                for &bound in &bounds {
                    let q = Query {
                        key,
                        branch,
                        cut,
                        bound,
                        cold: true,
                    };
                    let observed = service.point(q, env.pin, env.pin, &mut stats.cold)?;
                    let hot = service.point(
                        Query { cold: false, ..q },
                        env.pin,
                        env.pin,
                        &mut stats.preloaded,
                    )?;
                    if observed != hot {
                        return Err("resident path changed answer".into());
                    }
                    let winner = model::winner(&events, cut, bound);
                    let expected = winner.map(|e| *model::winner_fact(feed, key, e));
                    match (observed, winner) {
                        (Response::Absent, None) => stats.absent += 1,
                        (Response::Deleted(f), Some(v)) if v.deleted && Some(f) == expected => {
                            stats.deleted += 1
                        }
                        (Response::Live(f, page), Some(v))
                            if !v.deleted
                                && Some(f) == expected
                                && page == pages[(v.run * 4 + v.band) * BAND + v.slot] =>
                        {
                            stats.live += 1
                        }
                        _ => return Err("physical answer differs from complete scan".into()),
                    }
                    answers.extend_from_slice(&expected.map_or(0, |f| f.version).to_le_bytes());
                    stats.requests += 1;
                }
            }
        }
    }
    stats.answers = sha256_hex(&answers);
    for io in [&stats.cold, &stats.preloaded] {
        if io.data_reads as usize + stats.absent != stats.requests
            || io.replay_reads != 0
            || io.page_bytes as usize != stats.live * PAGE
        {
            return Err("wrong point work".into());
        }
    }
    Ok(stats)
}
