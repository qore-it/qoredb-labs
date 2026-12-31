use super::super::{changed, tuck::Capture};
use super::price::Meter;
use super::{
    BAD, Blob, Image, Media, Node, Result, Root, StoreId, banks, compact, digest, open, overwrite,
    propose, propose_at_age,
};
use crate::next::{Head, journal};
use std::collections::{BTreeMap, BTreeSet};

type Pins = BTreeMap<u64, Blob>;

pub(super) struct Choice {
    pub age: u8,
    pub base_revision: u64,
    pub bytes: u64,
}

// Offline writer input only. The selected roots and links remain the
// only inputs to lookup and recovery.
pub(super) type Schedule = BTreeMap<(u64, u64), Choice>;

pub(super) struct Seal {
    pub count: usize,
    pub bytes: u64,
    pub commitment: String,
}

pub(super) fn seal(pins: &Pins) -> Seal {
    let bytes = pins.values().map(|p| p.bytes).sum();
    let descriptors: Vec<_> = pins.values().collect();
    Seal {
        count: pins.len(),
        bytes,
        commitment: digest(&serde_json::to_vec(&descriptors).unwrap()),
    }
}

// Use the existing fence/count walk. A decoded base is input to the
// recipe, never an authority to follow the older node's child links.
pub(super) fn recover(
    media: &Media,
    domain: StoreId,
    rev: u64,
    roots: &[Root],
    expected: &Seal,
) -> Result<(u64, u64)> {
    if expected.count > journal::MAX_FILES || expected.bytes > journal::MAX_STAGE {
        return Err(BAD);
    }
    let mut retained = BTreeSet::new();
    let mut changed_pins = Pins::new();
    let mut size = 0;
    let mut reads = 0;
    let mut cold = 0;
    for root in roots {
        changed(
            root,
            rev,
            &mut |p| {
                if !retained.insert(p.id / 3) {
                    return Err(BAD);
                }
                Ok(())
            },
            &mut |p| {
                size += p.bytes;
                if size > expected.bytes
                    || changed_pins.len() >= expected.count
                    || changed_pins.insert(p.id / 3, p.clone()).is_some()
                {
                    return Err(BAD);
                }
                let image = open(media, domain, p, None)?;
                for record in image.records() {
                    reads += 1;
                    cold += record.bytes;
                }
                compact::encode(&image.node)
            },
        )?;
    }
    if changed_pins.len() != expected.count
        || size != expected.bytes
        || changed_pins.keys().any(|k| retained.contains(k))
        || seal(&changed_pins).commitment != expected.commitment
    {
        return Err(BAD);
    }
    Ok((reads, cold))
}

#[derive(Default)]
struct Access {
    known: Pins,
    loaded: BTreeMap<u64, Image>,
}

impl Access {
    fn remember(&mut self, pin: &Blob) {
        let current = self.known.entry(pin.id / 3).or_insert_with(|| pin.clone());
        assert_eq!(current, pin);
    }

    fn resolve(&self, original: &Blob) -> Blob {
        let selected = &self.known[&(original.id / 2)];
        assert_eq!(selected.revision, original.revision);
        selected.clone()
    }
}

#[derive(Default)]
pub(super) struct Model {
    media: Media,
    roots: [Root; 3],
    revision: u64,
    positions: u64,
    pairs: u64,
}

struct Output {
    node: Node,
    pin: Blob,
    frame: Vec<u8>,
}

impl Model {
    fn select(&self, domain: StoreId, trace: &Capture) -> Access {
        let mut access = Access::default();
        for pin in self.roots.iter().filter_map(|root| root.top.as_ref()) {
            access.remember(pin);
        }
        for pin in &trace.reads {
            let target = access.resolve(pin);
            let pair = pin.id / 2;
            if access.loaded.contains_key(&pair) {
                continue;
            }
            let image = open(&self.media, domain, &target, None).unwrap();
            for link in &image.node.children {
                access.remember(&link.pin);
            }
            access.loaded.insert(pair, image);
        }
        access
    }

    fn prepare(
        &self,
        head: &Head,
        trace: &Capture,
        access: &mut Access,
        plan: Option<&Schedule>,
    ) -> Vec<Output> {
        let mut pairs = self.pairs;
        let mut outputs = Vec::new();
        let mut retired = 0;
        for (pin, bytes) in &trace.writes {
            let pair = pin.id / 2;
            assert_eq!(head.revision, pin.revision);
            assert_eq!(digest(bytes), pin.digest);
            let original = banks::unframe(head.domain, pin, bytes.clone()).unwrap();
            let mut node = compact::decode(&original).unwrap();
            for link in &mut node.children {
                link.pin = access.resolve(&link.pin);
            }
            let old = access.loaded.get(&pair);
            if pair < self.pairs {
                assert!(old.is_some());
                retired += 1;
            } else {
                assert_eq!(pair, pairs);
                pairs += 1;
            }
            let (target, frame) = if let Some(plan) = plan {
                let expected = &plan[&(head.revision, pair)];
                let result = propose_at_age(
                    head.domain,
                    pair,
                    head.revision,
                    &node,
                    old,
                    Some(expected.age),
                )
                .unwrap();
                assert_eq!(result.0.bytes, expected.bytes);
                let anchor = if expected.age == 0 {
                    head.revision
                } else {
                    old.unwrap().anchor().0.revision
                };
                assert_eq!(anchor, expected.base_revision);
                result
            } else {
                propose(head.domain, pair, head.revision, &node, old).unwrap()
            };
            access.known.insert(pair, target.clone());
            outputs.push(Output {
                node,
                pin: target,
                frame,
            });
        }
        assert_eq!(pairs, head.pairs);
        assert!(retired + outputs.len() <= journal::MAX_FILES);
        outputs
    }

    pub(super) fn replay(
        &mut self,
        head: &Head,
        trace: &Capture,
        meter: &mut Meter,
        audit: &mut Audit,
    ) {
        self.replay_with(head, trace, meter, audit, None);
    }

    pub(super) fn replay_with(
        &mut self,
        head: &Head,
        trace: &Capture,
        meter: &mut Meter,
        audit: &mut Audit,
        plan: Option<&Schedule>,
    ) {
        let mut access = self.select(head.domain, trace);
        audit.inputs(trace, &access);
        meter.inputs(&access.loaded);
        if trace.writes.is_empty() {
            assert_eq!(head.revision, self.revision);
            return;
        }
        assert_eq!(head.revision, self.revision + 1);
        assert!(head.positions - self.positions <= crate::next::MAX_GROUP as u64);
        let outputs = self.prepare(head, trace, &mut access, plan);
        let mut roots = [
            head.order.clone(),
            head.requests.clone(),
            head.state.clone(),
        ];
        for root in &mut roots {
            root.top = root.top.as_ref().map(|p| access.resolve(p));
        }
        let pins: Pins = outputs
            .iter()
            .map(|o| (o.pin.id / 3, o.pin.clone()))
            .collect();
        assert_eq!(pins.len(), outputs.len());
        let manifest = seal(&pins);
        audit.disjoint(&pins);
        for out in &outputs {
            overwrite(&mut self.media, out.pin.id, &out.frame);
        }
        // The prior selection, including each old base, is still intact.
        let mut verified = vec![];
        for out in &outputs {
            let old = access.loaded.get(&(out.pin.id / 3));
            let image = open(&self.media, head.domain, &out.pin, old).unwrap();
            assert_eq!(image.node, out.node);
            verified.push((image, old));
        }
        meter.outputs(&verified);
        self.revision = head.revision;
        self.positions = head.positions;
        self.pairs = head.pairs;
        self.roots = roots;
        let (records, bytes) = recover(
            &self.media,
            head.domain,
            self.revision,
            &self.roots,
            &manifest,
        )
        .unwrap();
        assert!(records <= 2 * manifest.count as u64);
        meter.restart(records, bytes);
        audit.replace(head, trace, &verified, meter);
    }
}

struct Live {
    original: Blob,
    selected: Blob,
    base: Option<Blob>,
}

// Offline only. The publisher obtains every address from Access::resolve.
#[derive(Default)]
pub(super) struct Audit(BTreeMap<u64, Live>);

impl Audit {
    fn inputs(&self, trace: &Capture, access: &Access) {
        for p in &trace.reads {
            let live = &self.0[&(p.id / 2)];
            assert_eq!(*p, live.original);
            assert_eq!(access.resolve(p), live.selected);
        }
    }

    fn disjoint(&self, pins: &Pins) {
        for (pair, p) in pins {
            if let Some(live) = self.0.get(pair) {
                assert_ne!(p.id, live.selected.id);
                assert_ne!(Some(p.id), live.base.as_ref().map(|b| b.id));
            }
        }
    }

    fn replace(
        &mut self,
        head: &Head,
        trace: &Capture,
        verified: &[(Image, Option<&Image>)],
        meter: &mut Meter,
    ) {
        for ((p, raw), (image, _)) in trace.writes.iter().zip(verified) {
            let mut node = image.node.clone();
            for link in &mut node.children {
                let child = &self.0[&(link.pin.id / 3)];
                assert_eq!(link.pin, child.selected);
                link.pin = child.original.clone();
            }
            let body = compact::encode(&node).unwrap();
            assert_eq!(
                banks::frame(head.domain, p.revision, p.id, body).unwrap(),
                *raw
            );
            let old = self.0.insert(
                p.id / 2,
                Live {
                    original: p.clone(),
                    selected: image.pin.clone(),
                    base: image.base.as_ref().map(|(b, _)| b.clone()),
                },
            );
            if let Some(prior) = old {
                assert_eq!(prior.original.id ^ 1, p.id);
            }
        }
        assert_eq!(head.pairs, self.0.len() as u64);
        meter.stock(
            self.0
                .values()
                .flat_map(|live| std::iter::once(&live.selected).chain(live.base.iter())),
        );
    }

    pub(super) fn complete(&self, model: &Model, head: &Head, meter: &mut Meter) {
        let mut seen = BTreeSet::new();
        let mut stack = vec![];
        for (actual, canonical) in
            model
                .roots
                .iter()
                .zip([&head.order, &head.requests, &head.state])
        {
            let top = actual.top.as_ref().unwrap();
            assert_eq!(
                canonical.top.as_ref(),
                Some(&self.0[&(top.id / 3)].original)
            );
            stack.push(top.clone());
        }
        while let Some(p) = stack.pop() {
            assert!(seen.insert(p.id / 3));
            let live = &self.0[&(p.id / 3)];
            assert_eq!(p, live.selected);
            let image = open(&model.media, head.domain, &p, None).unwrap();
            assert_eq!(image.base.map(|v| v.0), live.base);
            stack.extend(image.node.children.into_iter().map(|link| link.pin));
        }
        assert_eq!(seen.len(), self.0.len());
        meter.finish_stock(model.pairs, &model.media);
    }
}
