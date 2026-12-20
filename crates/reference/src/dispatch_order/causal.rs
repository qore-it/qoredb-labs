use super::*;
use qoredb::handoff::branches::{Query, Select, View};
use qoredb::quorum::indexed::{
    Image, Serving,
    native::{Archive, Policy},
};
use qoredb_goals::{
    convergence::causal::PLAN,
    order::{self, causal as data},
};

pub(super) struct Probe(data::Extra);

impl Probe {
    fn new(arm: data::Arm) -> Self {
        Self(data::Extra {
            arm,
            builds: None,
            current_hits: Value::Null,
            queries: [0; 2],
            current_ns: [0; 2],
            starts_ns: [0; 2],
            rank_trace: vec![],
        })
    }
    pub(super) fn mode(&self) -> Serving {
        let policy = match self.0.arm.policy() {
            Some(0) => Policy::Scan,
            Some(16) => Policy::Sixteen,
            Some(255) => Policy::Adaptive,
            Some(_) => unreachable!("frozen policy"),
            None if self.0.arm == data::Arm::View => return Serving::View,
            None => return Serving::Index,
        };
        if self.0.arm.early() {
            Serving::Stream(policy)
        } else {
            Serving::Native(policy)
        }
    }

    pub(super) fn read<N: Network>(&mut self, link: &Link, l: &Leader<N>, v: &View) -> Result<()> {
        let text = order::payload(0, 0, 472);
        let first = text
            .split_ascii_whitespace()
            .next()
            .ok_or("no causal probe term")?;
        let mut pair = vec![];
        for (i, term) in [first, "absent-d070"].into_iter().enumerate() {
            let q = Query {
                start: 0,
                end: 255,
                text: Some(term.into()),
                select: Select::Latest,
            };
            self.0.starts_ns[i] = ns(link.clock);
            let answer = checked(l.read(0, Read::Page(v.clone(), q.clone(), None, 64)))?;
            self.0.current_ns[i] = ns(link.clock) - self.0.starts_ns[i];
            let Answer::Hits(page) = answer else {
                return Err("missing causal rank answer".into());
            };
            if page.next.is_some() || page.view != *v || page.query.as_ref() != Some(&q) {
                return Err("wrong current search scope".into());
            }
            let mut hits = vec![];
            for h in page.items {
                let d = h.doc;
                let score = h.score.ok_or("missing causal score")?;
                hits.push(json!([
                    d.key,
                    d.id.transaction,
                    d.id.ordinal,
                    score.numerator,
                    score.denominator,
                    sha(d.edit.text().ok_or("unexpected hidden hit")?.as_bytes())
                ]));
            }
            pair.push(hits);
        }
        self.0.current_hits = json!(pair);
        self.0.rank_trace = link.take()?;
        for (i, n) in link.nodes.iter().enumerate() {
            self.0.queries[i] = n
                .lock()
                .map_err(|_| "rank lock")?
                .native_queries()
                .unwrap_or(0);
        }
        Ok(())
    }

    pub(super) fn capture(
        &mut self,
        root: &Path,
        index: usize,
        link: &Link,
        image: &Image,
    ) -> Result<()> {
        let policy = match self.mode() {
            Serving::Native(p) | Serving::Stream(p) => p,
            _ => return Ok(()),
        };
        let read = |id: usize| -> Result<[data::Build; 3]> {
            let voter = link.nodes[id].lock().map_err(|_| "native lock")?;
            let frames = checked(voter.audit_construction())?;
            let terminal = checked(voter.audit_terminal())?;
            drop(voter);
            let mut bytes = vec![];
            let mut marks = vec![];
            for f in frames {
                bytes.extend_from_slice(&f.frame);
                marks.push(data::Build {
                    member: f.member,
                    through: f.through,
                    early: f.early,
                    policy: f.policy,
                    transcript_bytes: f.transcript_bytes,
                    reparsed_bytes: f.reparsed_bytes,
                    feature_bytes: f.feature_bytes,
                    feature_tokens: f.feature_tokens,
                    discarded_bytes: f.discarded_bytes,
                    discarded_tokens: f.discarded_tokens,
                    packed_bytes: f.packed_bytes,
                    frame_bytes: f.frame.len() as u64,
                    frame_sha256: sha(&f.frame),
                    feature_ns: f.feature_ns,
                    encode_ns: f.encode_ns,
                });
            }
            bytes.extend(terminal);
            let path = root.join(format!("selected-{index:03}-{id}.q71"));
            save(&path, &bytes)?;
            let file = fs::File::open(&path).map_err(|e| e.to_string())?;
            checked(Archive::open(&file, &image.anchor, id as u8, policy))?;
            marks
                .try_into()
                .map_err(|_| "incomplete causal marks".into())
        };
        self.0.builds = Some([read(0)?, read(1)?]);
        Ok(())
    }
}

pub(crate) fn run(root: &Path) -> Result<Value> {
    let (seed, binary_sha256) = delivery::setup(root)?;
    let mut samples = Vec::new();
    for (i, (arm, case)) in data::schedule().into_iter().enumerate() {
        let profile = order::lifecycle::Arm {
            frontier: false,
            passive: true,
        };
        let mut o = lifecycle::Observer::new(profile, Some(Probe::new(arm)));
        let base = layout::run_case(root, &seed, i, case, Some(&mut o))?;
        let extra = o.probe.take().ok_or("lost probe")?.0;
        let bytes = encode(&data::Sample {
            history: o.finish(base)?,
            extra,
        })?;
        if bytes.len() > 256 << 10 {
            return Err("oversized causal sample".into());
        }
        save(&root.join(format!("sample-{i:03}.json")), &bytes)?;
        samples.push(sha(&bytes));
    }
    let r = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(PLAN),
        binary_sha256,
        qualification: "none".into(),
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&r)?;
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":r.schema,"sha256":sha(&raw),"plan_sha256":r.plan_sha256,"binary_sha256":r.binary_sha256,
        "samples":r.samples.len(),"qualification":"none"}),
    )
}
