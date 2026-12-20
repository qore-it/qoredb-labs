use super::*;
use qoredb::handoff::branches::{Query, Select};
use qoredb::quorum::{Replica, Snapshot};
use qoredb_goals::{
    convergence::lifecycle as plan,
    order::{self, lifecycle as data},
};
use wave::Mark;

pub(super) struct Observer {
    pub(super) probe: Option<causal::Probe>,
    pub(super) address: Option<order::address::Extra>,
    pub arm: data::Arm,
    receipts: Vec<data::Observation>,
    drained: Vec<[data::Reading; 2]>,
    ranking: Vec<Value>,
    groups: [[u64; 2]; 3],
    search_ns: [[u64; 2]; 3],
}

fn capture(link: &Link, id: usize) -> Result<(Mark, data::Capture)> {
    let a = checked(
        link.nodes[id]
            .lock()
            .map_err(|_| "receipt lock")?
            .take_activation(),
    )?;
    let (open_handles, retired, retire_ns) = a.retirement;
    let at = |i: Instant| i.duration_since(link.clock).as_nanos() as u64;
    Ok((
        Mark {
            member: a.member,
            ledger_sequence: a.ledger_sequence,
            vote_bytes: a.vote_bytes,
            installed: a.installed,
            pending: a.pending,
            proof_through: a.proof_through,
            carried: a.carried,
            folds: a.folds,
            seals: a.seals,
            open_handles,
            retired,
            retire_ns,
        },
        data::Capture {
            member: a.member,
            term: a.term,
            domain: a.config.domain.0,
            generation: a.config.generation,
            through: a.through,
            policy: a.policy,
            digest: String::from_utf8(a.digest.to_vec()).map_err(|_| "bad head")?,
            interval: [at(a.begin), at(a.end)],
        },
    ))
}

impl Observer {
    pub(super) fn verify<N: Network>(
        &mut self,
        link: &Link,
        l: &Leader<N>,
        prior: [u64; 2],
        sync: Option<[Mark; 2]>,
        sync_end_ns: Option<u64>,
    ) -> Result<[Mark; 2]> {
        let (marked, capture) = match (self.arm.passive, sync) {
            (true, None) => {
                let (a, x) = capture(link, 0)?;
                let (b, y) = capture(link, 1)?;
                if x.digest != l.head().digest || y.digest != x.digest {
                    return Err("different receipt tip".into());
                }
                ([a, b], Some([x, y]))
            }
            (false, Some(m)) => (m, None),
            _ => return Err("unexpected observation method".into()),
        };
        let audit = |i: usize| {
            let n = link.nodes[i].lock().map_err(|_| "audit lock")?;
            wave_order::mark(&n, i as u8, prior[i], l)
        };
        let audit = [audit(0)?, audit(1)?];
        if marked != audit || self.receipts.len() >= 3 {
            return Err("mark differs from full post-read audit".into());
        }
        self.receipts.push(data::Observation {
            capture,
            sync_end_ns,
            checked_ns: ns(link.clock),
            audit,
        });
        Ok(marked)
    }

    pub(super) fn paid<N: Network>(
        &mut self,
        link: &Link,
        l: &Leader<N>,
        base: &[Snapshot; 2],
    ) -> Result<[u64; 2]> {
        let read = |i: usize| -> Result<data::Reading> {
            let n = link.nodes[i].lock().map_err(|_| "drain lock")?;
            let snap = checked(n.snapshot())?;
            let p = checked(n.projection())?;
            let c = checked(n.closure())?;
            let work = n.index_work();
            if snap.pending.is_some() || snap.head != *l.head() || p.debt != 0 || c.debt != 0 {
                return Err("unpaid window".into());
            }
            Ok(data::Reading {
                ledger: snap
                    .ledger
                    .checked_sub(base[i].ledger)
                    .ok_or("ledger reset")?,
                projection: snap
                    .projection
                    .checked_sub(base[i].projection)
                    .ok_or("projection reset")?,
                blocks: work.blocks,
                block_bytes: work.block_bytes,
                postings: work.postings,
                installed: p.durable,
                proof_through: c.durable.slot,
                catalog_commits: p.work.catalog_commits,
                owner_commits: p.work.owner_commits,
            })
        };
        let paid = [read(0)?, read(1)?];
        self.drained.push(paid);
        Ok(std::array::from_fn(|i| base[i].ledger + paid[i].ledger))
    }

    pub(super) fn search(&mut self, link: &Link, seed: &backup::Seal) -> Result<()> {
        let l = checked(Leader::elect(seed.config, 4, link))?;
        let text = order::payload(0, 0, 472);
        let first = text
            .split_ascii_whitespace()
            .next()
            .ok_or("missing probe term")?;
        let groups = || -> Result<u64> {
            let at = |i: usize| {
                link.nodes[i]
                    .lock()
                    .map(|n| n.index_work().fetched_groups)
                    .map_err(|_| "rank lock")
            };
            Ok(at(0)? + at(1)?)
        };
        for (g, slot) in [8, 16, 24].into_iter().enumerate() {
            let v = view(&l, 0, 0, Some(slot))?;
            let mut pair = vec![];
            for (j, term) in [first, "absent-d070"].into_iter().enumerate() {
                let q = Query {
                    start: 0,
                    end: 255,
                    select: Select::Latest,
                    text: Some(term.into()),
                };
                let before = groups()?;
                let start = Instant::now();
                let Answer::Hits(page) =
                    checked(l.read(0, Read::Page(v.clone(), q.clone(), None, 64)))?
                else {
                    return Err("missing ranked page".into());
                };
                self.search_ns[g][j] = ns(start);
                self.groups[g][j] = groups()?.checked_sub(before).ok_or("group counter reset")?;
                if page.next.is_some() || page.view != v || page.query.as_ref() != Some(&q) {
                    return Err("changed search cut or query".into());
                }
                let mut answers = vec![];
                for hit in page.items {
                    let doc = hit.doc;
                    let score = hit.score.ok_or("missing score")?;
                    let text = doc.edit.text().ok_or("hidden search hit")?;
                    answers.push(json!([
                        doc.key,
                        doc.id.transaction,
                        doc.id.ordinal,
                        score.numerator,
                        score.denominator,
                        sha(text.as_bytes())
                    ]));
                }
                pair.push(answers);
            }
            self.ranking.push(json!(pair));
        }
        Ok(())
    }
}

impl Observer {
    pub(super) fn new(arm: data::Arm, probe: Option<causal::Probe>) -> Self {
        Self {
            probe,
            address: None,
            arm,
            receipts: Vec::with_capacity(3),
            drained: Vec::with_capacity(3),
            ranking: vec![],
            groups: [[0; 2]; 3],
            search_ns: [[0; 2]; 3],
        }
    }

    pub(super) fn finish(self, base: order::layout::Sample) -> Result<data::Sample> {
        let mailbox_bytes = if self.arm.passive {
            2 * Replica::ACTIVATION_BYTES as u64
        } else {
            0
        };
        if mailbox_bytes > plan::RECEIPT {
            return Err("unfunded activation buffer".into());
        }
        Ok(data::Sample {
            arm: self.arm,
            base,
            mailbox_bytes,
            receipts: self
                .receipts
                .try_into()
                .map_err(|_| "incomplete receipt series")?,
            drained: self
                .drained
                .try_into()
                .map_err(|_| "incomplete drain series")?,
            ranking: Value::Array(self.ranking),
            groups: self.groups,
            search_ns: self.search_ns,
        })
    }
}

pub(crate) fn run(root: &Path) -> Result<Value> {
    let (seed, binary_sha256) = delivery::setup(root)?;
    let mut samples = vec![];
    for (i, (arm, case)) in data::schedule().into_iter().enumerate() {
        let mut o = Observer::new(arm, None);
        let base = layout::run_case(root, &seed, i, case, Some(&mut o))?;
        samples.push(o.finish(base)?);
    }
    let r = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(plan::PLAN),
        binary_sha256,
        qualification: "none".into(),
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let raw = encode(&r)?;
    if raw.len() > 4 << 20 {
        return Err("oversized lifecycle report".into());
    }
    save(&root.join("report.json"), &raw)?;
    Ok(
        json!({"schema":r.schema,"plan_sha256":r.plan_sha256,"binary_sha256":r.binary_sha256,
        "samples":r.samples.len(),"sha256":sha(&raw),"qualification":"none"}),
    )
}
