//! Rebuild the generated commands and every stream prefix from a scalar key map.
use super::*;
use qoredb_goals::canonical::digest_of;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
pub(super) mod waves;

#[derive(Clone, Serialize)]
struct Head {
    slot: u64,
    digest: String,
    policy: u8,
}

#[derive(Clone, Serialize)]
struct Pin {
    domain: [u8; 16],
    epoch: u8,
    group: u64,
    through: u64,
    checkpoint: u64,
    commitment: String,
}

#[derive(Serialize)]
struct View {
    branch: u8,
    cut: Pin,
    policy: u8,
}

#[derive(Serialize)]
struct Read {
    key: u8,
    select: Value,
    seen: Option<(Version, i64)>,
}

#[derive(Serialize)]
struct Put {
    key: u8,
    time: i64,
    edit: Value,
}

#[derive(Serialize)]
struct Input<'a> {
    actor: u8,
    id: u64,
    base: &'a View,
    reads: Vec<Read>,
    spans: Vec<(u8, u8)>,
    writes: Vec<Put>,
    unique: Vec<u8>,
}

#[derive(Serialize)]
struct Command<'a> {
    actor: u8,
    request: Request<'a>,
}
#[derive(Serialize)]
struct Request<'a> {
    id: u64,
    base: &'a View,
    action: Action<'a>,
}
#[derive(Serialize)]
enum Action<'a> {
    Checked {
        input: &'a Input<'a>,
        verdict: &'static str,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        linked: bool,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
struct Version {
    transaction: u64,
    ordinal: usize,
}

#[derive(Serialize)]
struct Document {
    key: u8,
    id: Version,
    previous: Option<Version>,
    time: i64,
    edit: Value,
}

#[derive(Serialize)]
struct Delivery {
    branch: u8,
    position: u64,
    request: u64,
    changes: Vec<Document>,
}

fn request(base: &View, case: Case, i: u8) -> Input<'_> {
    let mut t = Input {
        actor: 0,
        id: 100 + u64::from(i),
        base,
        reads: vec![],
        spans: vec![],
        writes: vec![],
        unique: vec![],
    };
    if i == 8 {
        t.id = 500;
        t.writes.push(Put {
            key: 41,
            time: 2,
            edit: json!({"Put":"intervening"}),
        });
        return t;
    }
    let add = |key| Put {
        key,
        time: 10,
        edit: json!({"Put":order::payload(i,key,case.bytes)}),
    };
    let latest = |key| Read {
        key,
        select: json!("Latest"),
        seen: None,
    };
    if case.wide {
        t.spans.push((0, 16));
        for key in 40..56 {
            t.reads.push(if i < 4 {
                latest(key)
            } else {
                Read {
                    key,
                    select: json!({"Effective":1}),
                    seen: None,
                }
            });
        }
    } else if case.race {
        match i {
            0 => {
                t.spans.push((0, 2));
                t.reads.extend([latest(40), latest(41)]);
            }
            1 => {
                t.unique.push(41);
                t.writes.push(add(41));
                return t;
            }
            2 => {
                t.reads.push(latest(42));
                return t;
            }
            3 => t.reads.push(Read {
                key: 41,
                select: json!({"Effective":1}),
                seen: None,
            }),
            _ => {}
        }
    }
    t.writes.extend([0, 1, 128, 129].map(|k| add(k + 2 * i)));
    t
}

pub(super) struct Run {
    pub parent: Value,
    pub tip: Value,
    pub inputs: Vec<Value>,
    pub input_bytes: u64,
    pub keys: Vec<String>,
    pub claims: Vec<(String, &'static str)>,
    pub commands: Vec<Value>,
    pub heads: Vec<Value>,
    pub receipts: Vec<Value>,
    pub plan: Value,
    pub useful: u64,
    probes: BTreeSet<(u8, Option<i64>)>,
    individual: u64,
}

struct Oracle {
    head: Head,
    data: BTreeMap<u8, (Version, i64)>,
    feed: Vec<Delivery>,
    cuts: Vec<String>,
}

impl Oracle {
    fn run(&mut self, inputs: &[Input<'_>], linked: bool) -> Result<Run> {
        let parent = json!(self.head);
        let mut commands = vec![];
        let mut heads = vec![];
        let mut keys = vec![];
        let mut claims = vec![];
        let mut receipts = vec![];
        let mut outcomes = vec![];
        let mut useful = 0;
        let mut input_bytes = 0;
        for t in inputs {
            let key = digest_of(&("quorum/input/v1", t))?;
            keys.push(key.clone());
            input_bytes += serde_json::to_vec(t)?.len() as u64;
            let conflict = t.reads.iter().any(|r| {
                let upper = r.select["Effective"].as_i64().unwrap_or(i64::MAX);
                self.data
                    .get(&r.key)
                    .copied()
                    .filter(|(_, time)| *time <= upper)
                    != r.seen
            });
            let verdict = if conflict {
                "Conflict"
            } else if t.unique.iter().any(|k| self.data.contains_key(k)) {
                "Exists"
            } else if t.writes.is_empty() {
                "ReadOnly"
            } else {
                "Committed"
            };
            let cmd = Command {
                actor: 0,
                request: Request {
                    id: t.id,
                    base: t.base,
                    action: Action::Checked {
                        input: t,
                        verdict,
                        linked,
                    },
                },
            };
            self.head.digest = if linked {
                digest_of(&("quorum/cut/v1", &self.head, &key, verdict))?
            } else {
                digest_of(&(&self.head, &cmd))?
            };
            claims.push((key, verdict));
            self.head.slot += 1;
            heads.push(json!(self.head));
            let position = self.head.slot;
            commands.push(json!(cmd));
            let mut changes = vec![];
            if verdict == "Committed" {
                for (ordinal, w) in t.writes.iter().enumerate() {
                    let id = Version {
                        transaction: position,
                        ordinal,
                    };
                    require(
                        self.data.insert(w.key, (id, w.time)).is_none(),
                        "unexpected generated overwrite",
                    )?;
                    useful += w.edit["Put"].as_str().expect("generated put").len() as u64;
                    changes.push(Document {
                        key: w.key,
                        id,
                        previous: None,
                        time: w.time,
                        edit: w.edit.clone(),
                    });
                }
            }
            let receipt =
                json!({"sequence":position,"store_id":t.base.cut.domain,"events":changes.len()});
            outcomes.push(json!({"receipt":receipt,"verdict":verdict}));
            receipts.push(receipt);
            if !changes.is_empty() {
                self.feed.push(Delivery {
                    branch: 0,
                    position,
                    request: t.id,
                    changes,
                });
            }
            self.cuts.push(digest_of(&self.feed)?);
        }
        let mut probes = BTreeSet::new();
        let mut individual = 0;
        let mut edges = 0;
        for (i, t) in inputs.iter().enumerate() {
            let mut local = BTreeSet::new();
            for r in &t.reads {
                local.insert((r.key, r.select["Effective"].as_i64()));
            }
            for &k in &t.unique {
                local.insert((k, None));
            }
            individual += local.len() as u64;
            edges += inputs[..i]
                .iter()
                .filter(|p| {
                    p.writes
                        .iter()
                        .any(|w| local.iter().any(|&(k, _)| k == w.key))
                })
                .count();
            probes.extend(local);
        }
        let count: usize = inputs.iter().map(|t| t.reads.len() + t.unique.len()).sum();
        let plan = json!({"outcomes":outcomes,"reused":vec![false;inputs.len()],
            "work":{"probes":probes.len(),"hits":count-probes.len(),"edges":edges,"levels":0,"workers":0}});
        Ok(Run {
            parent,
            tip: json!(self.head),
            inputs: inputs.iter().map(|t| json!(t)).collect(),
            input_bytes,
            keys,
            claims,
            commands,
            heads,
            receipts,
            plan,
            useful,
            probes,
            individual,
        })
    }
}

pub(super) struct History {
    pub initial: Value,
    pub rival: Option<Run>,
    pub target: Run,
    pub cuts: Vec<String>,
    pub lagging: Option<Vec<String>>,
    pub changes: Option<Changes>,
    pub measured_cut: bool,
    pub offer: Option<String>,
}

pub(super) struct Changes {
    pub touched: u64,
    pub changed: u64,
    pub bindings: u64,
    pub unique: u64,
    pub replay: u64,
}

fn genesis(domain: [u8; 16]) -> (View, Oracle) {
    let mut name = String::new();
    for b in domain {
        write!(name, "{b:02x}").expect("string");
    }
    let commitment = sha256_hex(name.as_bytes());
    let base = View {
        branch: 0,
        cut: Pin {
            domain,
            epoch: 1,
            group: 0,
            through: 0,
            checkpoint: 2,
            commitment: commitment.clone(),
        },
        policy: 0,
    };
    let head = Head {
        slot: 0,
        digest: commitment,
        policy: 0,
    };
    let oracle = Oracle {
        head,
        data: BTreeMap::new(),
        feed: vec![],
        cuts: vec![sha256_hex(b"[]")],
    };
    (base, oracle)
}

#[derive(Serialize)]
struct Config {
    domain: [u8; 16],
    generation: u64,
    design: &'static str,
    placement: [u8; 3],
}

fn config(domain: [u8; 16]) -> Config {
    Config {
        domain,
        generation: 1,
        design: "Complete",
        placement: [10, 20, 30],
    }
}

pub(super) fn genesis_text(domain: [u8; 16]) -> Result<(String, String)> {
    let (_, oracle) = genesis(domain);
    Ok((
        serde_json::to_string(&config(domain))?,
        serde_json::to_string(&oracle.head)?,
    ))
}

pub(super) fn build(domain: [u8; 16], case: Case, study: Study) -> Result<History> {
    let (base, mut oracle) = genesis(domain);
    let initial = json!(oracle.head);
    let mut requests: Vec<_> = (0..8).map(|i| request(&base, case, i)).collect();
    let preview = if matches!(study, Study::Incremental | Study::Cut) {
        let mut empty = Oracle {
            head: oracle.head.clone(),
            data: BTreeMap::new(),
            feed: vec![],
            cuts: vec![],
        };
        Some(empty.run(&requests, false)?)
    } else {
        None
    };
    let rival = case
        .race
        .then(|| oracle.run(&[request(&base, case, 8)], false))
        .transpose()?;
    if study == Study::Vote && case.race {
        requests[3].reads.push(Read {
            key: 42,
            select: json!("Latest"),
            seen: None,
        });
    }
    let mut changes = preview.as_ref().map(|p| {
        let touched = p
            .probes
            .iter()
            .filter(|(k, _)| oracle.data.contains_key(k))
            .count() as u64;
        let changed = p
            .probes
            .iter()
            .filter(|(k, at)| {
                oracle
                    .data
                    .get(k)
                    .is_some_and(|(_, t)| *t <= at.unwrap_or(i64::MAX))
            })
            .count() as u64;
        Changes {
            touched,
            changed,
            bindings: 0,
            unique: p.probes.len() as u64,
            replay: p.individual,
        }
    });
    let target = oracle.run(&requests, case.arm.linked())?;
    let offer = if case.arm.linked() {
        let config = config(domain);
        Some(digest_of(&(
            "quorum/offer/v1",
            config,
            2u64,
            case.arm,
            &target.keys,
        ))?)
    } else {
        None
    };
    if let (Some(p), Some(c)) = (preview, changes.as_mut()) {
        c.bindings = p
            .claims
            .iter()
            .zip(&target.claims)
            .filter(|(before, after)| before == after)
            .count() as u64;
    }
    let lagging = if study != Study::Late {
        let mut pages = Vec::new();
        for start in (1..=oracle.head.slot).step_by(2) {
            let page: Vec<_> = oracle
                .feed
                .iter()
                .filter(|d| (start..start + 2).contains(&d.position))
                .collect();
            pages.push(digest_of(&page)?);
        }
        Some(pages)
    } else {
        None
    };
    Ok(History {
        initial,
        rival,
        target,
        cuts: oracle.cuts,
        lagging,
        changes,
        measured_cut: study == Study::Cut,
        offer,
    })
}
