use super::{
    BLOCK, Banks, Capture, Known, Member, Stage, banks, compact, digest, remember, seal, verify,
};
use crate::next::{Blob, Head, INDEX_PAIRS_PER_EXTENT, StoreId, journal};
use std::collections::{BTreeMap, BTreeSet};

type Footprint = BTreeMap<u64, u64>;

fn occupied(m: &Member, blocks: &mut Footprint) {
    let end = u64::from(m.at.offset) + m.pin.bytes;
    let used = blocks.entry(m.at.bank).or_default();
    *used = (*used).max(end.div_ceil(BLOCK));
}

fn size(blocks: &Footprint) -> u64 {
    blocks.values().sum()
}

#[derive(Default)]
pub(super) struct Meter {
    pub selected: u64,
    pub written: u64,
    pub leaf_blocks: u64,
    pub leaves: u64,
    pub min_leaves: Option<u64>,
    pub pooled_reads: u64,
    pub pooled_writes: u64,
    pub guests: u64,
    pub hosts: u64,
    pub syncs: u64,
    pub bytes: u64,
    pub max_stage: u64,
    pub max_restart: u64,
    pub peak_overlap: u64,
    pub end_live: u64,
    pub end_bytes: u64,
    pub end_touched: u64,
    pub end_stranded: u64,
    pub single_survivors: u64,
}

#[derive(Default)]
pub(super) struct Model {
    media: Banks,
    roots: Vec<Member>,
    revision: u64,
    pairs: u64,
}

impl Model {
    fn follow(&self, domain: StoreId, reads: &[Blob], meter: &mut Meter) -> Known {
        // Only a parent or selected root supplies an address, never the oracle.
        let mut known = Known::new();
        for root in &self.roots {
            remember(&mut known, root.clone()).unwrap();
        }
        let mut footprint = Footprint::new();
        let mut birth = BTreeMap::<u64, u64>::new();
        let mut seen = BTreeSet::new();
        for pin in reads {
            let m = &known[&pin.id];
            assert_eq!(m.pin.revision, pin.revision);
            if !seen.insert(pin.id) {
                continue;
            }
            *birth.entry(pin.revision).or_default() += pin.bytes;
            occupied(m, &mut footprint);
            let (_, links) = m.read(domain, &self.media).unwrap();
            for child in links {
                remember(&mut known, child).unwrap();
            }
        }
        meter.selected += size(&footprint);
        meter.pooled_reads += birth.values().map(|n| n.div_ceil(BLOCK)).sum::<u64>();
        known
    }

    fn pack(
        &self,
        head: &Head,
        trace: &Capture,
        known: &Known,
        meter: &mut Meter,
    ) -> (Stage, Vec<Member>) {
        assert_eq!(head.revision, self.revision + 1);
        let mut stage = Stage::default();
        let mut pairs = self.pairs;
        let mut leaves = 0;
        let mut total = 0;
        let mut retiring = 0;
        for (pin, raw) in &trace.writes {
            assert_eq!(digest(raw), pin.digest);
            assert_eq!(pin.revision, head.revision);
            if pin.id / 2 < self.pairs {
                // The inherited logical twin need not be the predecessor's
                // physical bank. Require its checked input, not just its ID.
                let old = &known[&(pin.id ^ 1)];
                assert!(trace.reads.iter().any(|p| p.id == old.pin.id));
                retiring += 1;
            } else {
                assert_eq!(pin.id, 2 * pairs);
                pairs += 1;
            }
            let body = banks::unframe(head.domain, pin, raw.clone()).unwrap();
            let node = compact::decode(&body).unwrap();
            if node.children.is_empty() {
                leaves += 1;
                meter.leaf_blocks += pin.bytes.div_ceil(BLOCK);
            }
            total += pin.bytes;
            stage
                .add(head.domain, pin.id, pin.revision, node, known)
                .unwrap();
        }
        assert_eq!(pairs, head.pairs);
        assert!(stage.members.len() + retiring <= journal::MAX_FILES);
        meter.leaves += leaves;
        meter.min_leaves = Some(meter.min_leaves.map_or(leaves, |n| n.min(leaves)));
        meter.pooled_writes += total.div_ceil(BLOCK);
        let mut roots = vec![];
        for root in [&head.order, &head.requests, &head.state] {
            if let Some(pin) = &root.top {
                let m = if pin.revision == head.revision {
                    stage.paths.remove(&pin.id).unwrap();
                    &stage.members[&pin.id]
                } else {
                    &known[&pin.id]
                };
                assert_eq!(m.pin.revision, pin.revision);
                roots.push(m.clone());
            }
        }
        assert!(stage.paths.is_empty());
        (stage, roots)
    }

    pub(super) fn replay(
        &mut self,
        head: &Head,
        trace: &Capture,
        meter: &mut Meter,
        oracle: &mut Oracle,
    ) {
        let known = self.follow(head.domain, &trace.reads, meter);
        oracle.check_inputs(trace, &known);
        if trace.writes.is_empty() {
            assert_eq!(self.revision, head.revision);
            return;
        }
        let (stage, roots) = self.pack(head, trace, &known, meter);
        let selected = oracle.footprint();
        let mut touched = BTreeSet::new();
        let mut blocks = 0;
        let mut bytes = 0;
        for (&bank, buf) in &stage.output {
            // Even a torn write to any of these banks cannot touch old state.
            assert!(!selected.contains_key(&bank));
            blocks += (buf.len() as u64).div_ceil(BLOCK);
            bytes += buf.len() as u64;
            touched.insert(bank / 2 / INDEX_PAIRS_PER_EXTENT);
        }
        assert!(bytes <= journal::MAX_STAGE);
        meter.max_stage = meter.max_stage.max(bytes);
        meter.peak_overlap = meter.peak_overlap.max(size(&selected) + blocks);
        meter.syncs += touched.len() as u64;
        meter.written += blocks;
        meter.bytes += bytes;
        meter.hosts += stage.output.len() as u64;
        meter.guests += (stage.members.len() - stage.output.len()) as u64;
        meter.max_restart = meter.max_restart.max(stage.members.len() as u64);
        let expected = seal(&stage.members);
        stage.write(&mut self.media);
        verify(head.domain, &self.media, &roots, head.revision, &expected).unwrap();
        self.revision = head.revision;
        self.pairs = head.pairs;
        self.roots = roots;
        oracle.replace(head, trace, &stage, &self.media);
        for (root, m) in [&head.order, &head.requests, &head.state]
            .into_iter()
            .filter(|root| root.top.is_some())
            .zip(&self.roots)
        {
            let (node, _) = m.read(head.domain, &self.media).unwrap();
            assert_eq!((node.count, node.level), (root.count, root.height));
            assert_eq!(root.top.as_ref(), Some(&oracle.live[&(m.pin.id / 2)].0));
        }
    }
}

// Offline reachability and accounting only. A failure invalidates the model;
// this index never chooses a placement or supplies a read path.
#[derive(Default)]
pub(super) struct Oracle {
    live: BTreeMap<u64, (Blob, Member)>,
    last_write: BTreeMap<u64, u64>,
}

impl Oracle {
    fn check_inputs(&self, trace: &Capture, known: &Known) {
        for pin in &trace.reads {
            let (original, member) = &self.live[&(pin.id / 2)];
            assert_eq!(pin, original);
            assert_eq!(&known[&pin.id], member);
        }
    }

    fn footprint(&self) -> Footprint {
        let mut blocks = Footprint::new();
        for (_, m) in self.live.values() {
            occupied(m, &mut blocks);
        }
        blocks
    }

    fn replace(&mut self, head: &Head, trace: &Capture, stage: &Stage, media: &Banks) {
        for (pin, raw) in &trace.writes {
            let original =
                compact::decode(&banks::unframe(head.domain, pin, raw.clone()).unwrap()).unwrap();
            let m = stage.members[&pin.id].clone();
            let (mut node, children) = m.read(head.domain, media).unwrap();
            for (link, child) in node.children.iter_mut().zip(children) {
                let (prior, selected) = &self.live[&(child.pin.id / 2)];
                assert_eq!(selected, &child);
                link.pin = prior.clone();
            }
            assert_eq!(node, original);
            let prev = self.live.insert(pin.id / 2, (pin.clone(), m));
            if let Some((old, _)) = prev {
                assert_eq!(pin.id, old.id ^ 1);
                assert!(old.revision < pin.revision);
            }
        }
        assert_eq!(self.live.len() as u64, head.pairs);
        for (&id, raw) in &stage.output {
            self.last_write.insert(id, raw.len() as u64);
        }
        // Every live guest still has a live host.
        for (_, m) in self.live.values() {
            let host = &self.live[&(m.at.bank / 2)].1;
            assert_eq!(host.pin.id, m.at.bank);
            assert_eq!(host.at.offset, 0);
            assert_eq!(host.pin.revision, m.pin.revision);
        }
    }

    pub(super) fn audit(&self, domain: StoreId, model: &Model, meter: &mut Meter) {
        let mut stack = model.roots.clone();
        let mut seen = BTreeSet::new();
        let mut live_bytes = BTreeMap::<u64, u64>::new();
        while let Some(m) = stack.pop() {
            assert!(seen.insert(m.pin.id / 2));
            assert_eq!(self.live[&(m.pin.id / 2)].1, m);
            let (_, children) = m.read(domain, &model.media).unwrap();
            stack.extend(children);
            *live_bytes.entry(m.at.bank).or_default() += m.pin.bytes;
        }
        assert_eq!(seen.len(), self.live.len());
        meter.end_live = size(&self.footprint());
        meter.end_bytes = live_bytes.values().sum();
        meter.end_touched = model
            .media
            .values()
            .map(|v| (v.len() as u64).div_ceil(BLOCK))
            .sum();
        for (bank, bytes) in live_bytes {
            let unused = self.last_write[&bank] - bytes;
            meter.end_stranded += unused;
            if unused > 0 && self.live[&(bank / 2)].1.pin.bytes == bytes {
                meter.single_survivors += 1;
            }
        }
    }
}
