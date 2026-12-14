//! Serving from a pinned commitment, without the builder's full history.
use super::{
    Choice, Fact, KEYS, PAGE, Result, STARS,
    compact::{self, Codec, Prediction},
    index::{self, HEADER, Hash, word},
};
use crate::edge::{self, PAGES, canopy::WIDTH, temporal::open};
use serde::Serialize;
use std::{
    fs::{self, File},
    os::unix::fs::FileExt,
    path::Path,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Query {
    pub key: u32,
    pub branch: u8,
    pub cut: u16,
    pub choice: Choice,
    pub page: usize,
}

#[derive(PartialEq, Eq, Debug, Serialize)]
pub enum State {
    Live,
    Deleted,
    NeverExisted,
    Absent,
    Unauthorized,
    NotRetained,
    CoverageGap,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
pub struct Fence {
    pub anchor: Hash,
    pub epoch: u64,
    pub tenant: u32,
    pub branches: u8,
    pub purged: Option<u64>,
}

impl Fence {
    pub fn allowed(anchor: Hash) -> Self {
        Self {
            anchor,
            epoch: 4,
            tenant: 7,
            branches: 7,
            purged: None,
        }
    }
}

#[derive(Default, Serialize, Clone, Copy, Debug)]
pub struct Meter {
    pub data: u64,
    pub auxiliary: u64,
    pub feed: u64,
    pub resident: u64,
}

#[derive(Debug, Serialize)]
pub struct Answer {
    pub query: Query,
    pub anchor: Hash,
    pub state: State,
    pub selected: Option<Fact>,
    #[serde(skip)]
    pub payload: Option<Vec<u8>>,
}

impl Answer {
    pub fn hit(&self) -> bool {
        self.state == State::Live && self.payload.as_ref().is_some_and(|b| edge::count(b) > 0)
    }
}

pub struct Reader {
    anchor: Vec<u8>,
    index: File,
    cached: Option<Vec<u8>>,
    feed: File,
    data: File,
    expected: Hash,
    formula: bool,
    flat: bool,
    compact: Option<Codec>,
    pub meter: Meter,
}

#[derive(Default)]
struct Route {
    records: Vec<(usize, usize)>,
    expected_position: Option<Option<u16>>,
}

fn get(file: &File, offset: usize, n: usize) -> Result<Vec<u8>> {
    let mut raw = vec![0; n];
    file.read_exact_at(&mut raw, offset as u64)
        .map_err(|_| "incomplete physical record")?;
    Ok(raw)
}

fn load(dir: &Path, path: &str) -> Result<File> {
    File::open(dir.join(path)).map_err(|_| format!("missing {path}"))
}

impl Reader {
    pub fn new(dir: &Path, layout: &str, expected: Hash, resident: bool) -> Result<Self> {
        let anchor = fs::read(dir.join("anchor.bin")).map_err(|_| "missing commitment")?;
        let compact = compact::CODECS.into_iter().find(|c| c.name() == layout);
        if (compact.is_none() && !super::LAYOUTS.contains(&layout))
            || anchor.len() < HEADER
            || edge::digest(b"pinned", &[&anchor]) != expected
            || &anchor[..8] != b"SELECT24"
            || anchor[96..128]
                != edge::digest(b"temporal-coverage", &[&anchor[..96], &anchor[128..]])
        {
            return Err("untrusted temporal manifest".into());
        }
        let formula = layout == "Formula";
        let flat = layout == "Flat";
        let index = load(dir, "index.bin")?;
        let feed = load(dir, "feed.bin")?;
        let data = load(dir, "records.bin")?;
        let n = word(&anchor, 16) as usize;
        let expected_bytes =
            HEADER + if formula { 0 } else { 16 * KEYS } + 32 * (index::FEED_PAGES + n / PAGE);
        if anchor[28]
            != match compact {
                None => 0,
                Some(Codec::Ticks) => 1,
                _ => 2,
            }
            || anchor.len() != expected_bytes
            || n > KEYS * PAGE
            || !n.is_multiple_of(PAGE)
            || (n == 0) != formula
            || word(&anchor, 24) != 7
            || compact.is_some() && !compact::WIDTHS.contains(&(anchor[29] as usize))
            || word(&anchor, 8) != 4
            || index.metadata().map_err(|_| "index size")?.len() != n as u64
            || data.metadata().map_err(|_| "record size")?.len() != (STARS * PAGES * WIDTH) as u64
            || feed.metadata().map_err(|_| "feed size")?.len() != (index::FEED_PAGES * PAGE) as u64
        {
            return Err("incomplete serving layout".into());
        }
        let cached = if resident {
            Some(get(&index, 0, n)?)
        } else {
            None
        };
        let mut r = Self {
            anchor,
            index,
            cached,
            feed,
            data,
            expected,
            formula,
            flat,
            compact,
            meter: Meter::default(),
        };
        if resident {
            for (i, bytes) in r.cached.as_deref().unwrap().chunks(PAGE).enumerate() {
                r.checked(i, bytes)?;
            }
            if compact.is_some() {
                r.cached = Some(compact::resident(&r.anchor, r.cached.as_deref().unwrap())?);
            }
        }
        r.meter = Meter::default();
        Ok(r)
    }

    fn checked(&self, i: usize, bytes: &[u8]) -> Result<()> {
        let a = HEADER + if self.formula { 0 } else { 16 * KEYS } + 32 * i;
        if bytes.len() != PAGE
            || self.anchor.get(a..a + 32) != Some(&edge::digest(b"auxiliary", &[bytes])[..])
        {
            return Err("missing route or feed coverage".into());
        }
        Ok(())
    }

    pub fn authorized(&self, branch: u8, fence: Fence) -> bool {
        branch < 3
            && fence.anchor == self.expected
            && fence.epoch == 4
            && fence.tenant == 7
            && fence.branches >> branch & 1 == 1
    }

    pub fn transaction(
        &mut self,
        branch: u8,
        position: u16,
        fence: Fence,
        current: Fence,
    ) -> Result<Vec<Fact>> {
        if !self.authorized(branch, fence) || !(1..=18).contains(&position) {
            return Err("outside feed".into());
        }
        let band = if position <= 9 {
            0
        } else {
            1 + branch as usize
        };
        let first = (band * 9 + (position as usize - 1) % 9) * KEYS * 32;
        let page = first / PAGE;
        let raw = get(&self.feed, page * PAGE, PAGE)?;
        self.meter.feed += 1;
        self.checked(word(&self.anchor, 16) as usize / PAGE + page, &raw)?;
        let start = first % PAGE;
        let rows = raw[start..start + KEYS * 32]
            .as_chunks::<32>()
            .0
            .iter()
            .map(|b| Fact::parse(b))
            .collect::<Result<Vec<_>>>()?;
        if rows
            .iter()
            .any(|v| v.band as usize != band || v.position != position)
            || !rows.windows(2).all(|w| w[0].key < w[1].key)
        {
            return Err("wrong feed transaction".into());
        }
        if fence != current || rows.iter().any(|r| Some(r.version) == current.purged) {
            return Err("unavailable transaction".into());
        }
        Ok(rows)
    }

    fn entry(&mut self, key: u32) -> Result<Option<Vec<u8>>> {
        let pointers = &self.anchor[HEADER..HEADER + 16 * KEYS];
        let Ok(i) = pointers
            .as_chunks::<16>()
            .0
            .binary_search_by_key(&key, |r| word(r, 0))
        else {
            return Ok(None);
        };
        let row = &pointers[i * 16..];
        let at = word(row, 4) as usize;
        let n = word(row, 8) as usize;
        if self.compact.is_none() && word(row, 12) as usize != i
            || n < if self.compact.is_some() { 20 } else { 32 }
            || at % PAGE + n > PAGE
            || at + n > word(&self.anchor, 16) as usize
        {
            return Err("wrong key directory bounds".into());
        }
        let out = if let Some(bytes) = &self.cached {
            self.meter.resident += n as u64;
            let off = if self.compact.is_some() {
                word(row, 12) as usize
            } else {
                at
            };
            bytes
                .get(off..off + n)
                .ok_or("missing resident entry")?
                .to_vec()
        } else {
            let raw = get(&self.index, at / PAGE * PAGE, PAGE)?;
            self.meter.auxiliary += 1;
            self.checked(at / PAGE, &raw)?;
            raw[at % PAGE..at % PAGE + n].to_vec()
        };
        if word(&out, 0) != key {
            return Err("wrong mapped key".into());
        }
        Ok(Some(out))
    }

    fn route(&mut self, q: Query) -> Result<Route> {
        let tail = 1 + q.branch as usize;
        let mut both = false;
        let mut expected_position = None;
        let (early, late, second) = if self.formula {
            if !(1..=KEYS as u32).contains(&q.key) {
                return Ok(Route::default());
            }
            let at = 4 * (q.key as usize - 1);
            let use_tail = match q.choice {
                Choice::Latest => true,
                Choice::Oldest => false,
                Choice::Recorded(t) => t > 9,
                Choice::Effective(t) => t >= 30,
                Choice::Exact(_) => {
                    both = true;
                    false
                }
            };
            (at, at + tail, use_tail)
        } else {
            let Some(r) = self.entry(q.key)? else {
                return Ok(Route::default());
            };
            let a = r[4] as usize;
            let b = r[4 + tail] as usize;
            if self.flat {
                if r.len() != 32 + 36 * 48 {
                    return Err("incomplete Flat directory".into());
                }
                let mut facts = Vec::with_capacity(36);
                for item in r[32..].as_chunks::<48>().0 {
                    let v = Fact::parse(&item[..32])?;
                    if v.key != q.key
                        || word(item, 32) != u32::from(r[4 + v.band as usize])
                        || word(item, 40) as usize != v.slot()
                    {
                        return Err("wrong exact locator".into());
                    }
                    facts.push(v);
                }
                let picked = pick(&facts, q);
                if picked.is_none() {
                    return Ok(Route::default());
                }
                (a, b, picked.is_some_and(|v| v.band != 0))
            } else {
                let tail_hit = match q.choice {
                    Choice::Effective(t) if self.compact.is_some() => match compact::resolve(
                        self.compact.unwrap(),
                        self.anchor[29] as usize,
                        &r,
                        q.branch,
                        q.cut,
                        t,
                    )? {
                        Prediction::Band(later) => later,
                        Prediction::Position(position) => {
                            expected_position = Some(position);
                            position.is_some_and(|pos| pos > 9)
                        }
                    },
                    Choice::Effective(t) => {
                        let off = 8 + 8 * q.branch as usize;
                        let at = word(&r, off) as usize;
                        let n = word(&r, off + 4) as usize;
                        let steps = r
                            .get(at..at + 16 * n)
                            .ok_or("wrong step table")?
                            .as_chunks::<16>()
                            .0;
                        let i = steps.partition_point(|s| {
                            i64::from_le_bytes(s[..8].try_into().unwrap()) <= t
                        });
                        let v = steps
                            .get(i.checked_sub(1).ok_or("uncovered event bound")?)
                            .ok_or("missing switch")?;
                        q.cut as u32 > 9 + word(v, 8)
                    }
                    Choice::Recorded(t) => t > 9,
                    Choice::Latest => true,
                    Choice::Oldest => false,
                    Choice::Exact(_) => {
                        both = true;
                        false
                    }
                };
                (a, b, tail_hit)
            }
        };
        let records = if q.cut <= 9 || !second && !both {
            vec![(early, 0)]
        } else if both {
            vec![(early, 0), (late, tail)]
        } else {
            vec![(late, tail)]
        };
        Ok(Route {
            records,
            expected_position,
        })
    }

    pub fn point(&mut self, q: Query, selected: Fence, current: Fence) -> Result<Answer> {
        let anchor = self.expected;
        let response = |state, selected, payload| Answer {
            query: q,
            anchor,
            state,
            selected,
            payload,
        };
        if q.branch >= 3 || q.cut > 18 || q.page >= PAGES || selected.anchor != self.expected {
            return Ok(response(State::CoverageGap, None, None));
        }
        if selected.tenant != 7 || selected.epoch != 4 || selected.branches >> q.branch & 1 == 0 {
            return Ok(response(State::Unauthorized, None, None));
        }
        let mut answer = response(
            if matches!(q.choice, Choice::Exact(_)) {
                State::Absent
            } else {
                State::NeverExisted
            },
            None,
            None,
        );
        let route = self.route(q)?;
        for (ordinal, band) in route.records {
            let bytes = get(&self.data, (ordinal * PAGES + q.page) * WIDTH, WIDTH)?;
            self.meter.data += 1;
            let root = self.anchor[32..64].try_into().unwrap();
            let id = self.anchor[64..96].try_into().unwrap();
            let opened = open(&bytes, &root, &id, ordinal, q.page)?;
            if opened.facts[0].key != q.key || opened.facts[0].band as usize != band {
                return Err("routed to a different key or branch".into());
            }
            if let Some(v) = pick(&opened.facts, q) {
                if answer.selected.is_some() {
                    return Err("duplicate exact identity".into());
                }
                answer = if current.purged == Some(v.version) {
                    response(State::NotRetained, Some(v), None)
                } else if v.deleted {
                    response(State::Deleted, Some(v), None)
                } else {
                    response(State::Live, Some(v), Some(opened.payload(v)?))
                };
            }
        }
        if selected != current {
            return Ok(response(State::Unauthorized, None, None));
        }
        if route
            .expected_position
            .is_some_and(|pos| pos != answer.selected.map(|v| v.position))
        {
            return Err("time vector disagrees with authenticated record".into());
        }
        Ok(answer)
    }
}

fn pick(facts: &[Fact], q: Query) -> Option<Fact> {
    let mut chosen: Option<Fact> = None;
    for &v in facts {
        if v.position > q.cut || v.band != 0 && v.band != q.branch + 1 {
            continue;
        }
        let replace = match q.choice {
            Choice::Latest => chosen.is_none_or(|a| a.position < v.position),
            Choice::Oldest => chosen.is_none_or(|a| a.position > v.position),
            Choice::Exact(id) => v.version == id,
            Choice::Recorded(t) => {
                v.position <= t && chosen.is_none_or(|a| a.position < v.position)
            }
            Choice::Effective(t) => {
                v.effective <= t
                    && chosen.is_none_or(|a| (a.effective, a.position) < (v.effective, v.position))
            }
        };
        if replace {
            chosen = Some(v);
        }
    }
    chosen
}
