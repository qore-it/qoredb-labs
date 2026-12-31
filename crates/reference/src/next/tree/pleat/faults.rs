use super::super::{Row, tuck::Capture};
use super::price::Meter;
use super::replay::{Audit, Model, recover, seal};
use super::{
    Blob, HOMES, Image, Media, Node, Root, StoreId, frame, open, overwrite, propose, put_pin,
};
use crate::next::{Engine, IndexLayout, Layout};
use qoredb::{Mutation, Operation, TransactionRequest};
use std::collections::BTreeMap;

const DOMAIN: StoreId = StoreId([7; 16]);

#[test]
fn twill_cannot_skip_age_or_force_an_unavailable_base() {
    use super::propose_at_age;
    let a = leaf(1);
    let b = leaf(2);
    assert!(propose_at_age(DOMAIN, 0, 1, &a, None, Some(1)).is_err());
    let (pin, raw) = propose_at_age(DOMAIN, 0, 1, &a, None, Some(0)).unwrap();
    let mut media = Media::from([(pin.id, raw)]);
    let full = open(&media, DOMAIN, &pin, None).unwrap();
    assert!(propose_at_age(DOMAIN, 0, 2, &b, Some(&full), Some(2)).is_err());
    let mut prior = full;
    for age in 1..=3 {
        let (next, bytes) =
            propose_at_age(DOMAIN, 0, 1 + age as u64, &b, Some(&prior), Some(age)).unwrap();
        overwrite(&mut media, next.id, &bytes);
        prior = open(&media, DOMAIN, &next, None).unwrap();
        assert_eq!(prior.anchor().0, &pin);
    }
    assert!(propose_at_age(DOMAIN, 0, 5, &b, Some(&prior), Some(4)).is_err());
    media.remove(&pin.id);
    assert!(open(&media, DOMAIN, &prior.pin, None).is_err());
}

#[test]
fn twill_may_choose_a_larger_patch_without_changing_the_base() {
    let (p, raw) = propose(DOMAIN, 0, 1, &leaf(1), None).unwrap();
    let mut media = Media::from([(p.id, raw)]);
    let prior = open(&media, DOMAIN, &p, None).unwrap();
    let mut other = leaf(2);
    for row in &mut other.rows {
        row.v.fill(23);
    }
    let (short, _) = propose(DOMAIN, 0, 2, &other, Some(&prior)).unwrap();
    let (long, bytes) = super::propose_at_age(DOMAIN, 0, 2, &other, Some(&prior), Some(1)).unwrap();
    assert!(long.bytes > short.bytes);
    overwrite(&mut media, long.id, &bytes);
    let actual = open(&media, DOMAIN, &long, None).unwrap();
    assert_eq!(actual.anchor().0, &p);
    assert_eq!(actual.node, other);
    assert_eq!(restart(&media, &long).unwrap().0, 2);
}

fn leaf(hot: u8) -> Node {
    let rows: Vec<_> = (0..12)
        .map(|i| Row {
            k: vec![i],
            v: vec![if i == 7 { hot } else { i }; 64],
        })
        .collect();
    Node {
        level: 1,
        count: rows.len() as u64,
        lo: vec![0],
        hi: vec![11],
        rows,
        children: vec![],
    }
}

fn restart(media: &Media, pin: &Blob) -> super::Result<(u64, u64)> {
    let root = Root {
        height: 1,
        count: 12,
        top: Some(pin.clone()),
    };
    let manifest = seal(&BTreeMap::from([(pin.id / 3, pin.clone())]));
    recover(media, DOMAIN, pin.revision, &[root], &manifest)
}

#[test]
fn lost_publishers_do_not_damage_the_base_or_select_the_wrong_attempt() {
    let mut media = Media::new();
    let mut previous: Option<Image> = None;
    let mut retired = 0;
    for rev in 1..=33 {
        let node = leaf(rev as u8);
        let (p, bytes) = propose(DOMAIN, 0, rev, &node, previous.as_ref()).unwrap();
        let (wrong, abandoned) = propose(DOMAIN, 0, rev, &leaf(250), previous.as_ref()).unwrap();
        assert_eq!(wrong.id, p.id);
        assert_ne!(wrong.digest, p.digest);
        for cut in [abandoned.len() / 2, abandoned.len()] {
            overwrite(&mut media, wrong.id, &abandoned[..cut]);
            if let Some(old) = &previous {
                assert_eq!(open(&media, DOMAIN, &old.pin, None).unwrap().node, old.node);
                assert!(restart(&media, &old.pin).is_ok());
            }
            assert!(restart(&media, &p).is_err());
        }
        overwrite(&mut media, p.id, &bytes);
        assert!(restart(&media, &wrong).is_err());
        let actual = open(&media, DOMAIN, &p, previous.as_ref()).unwrap();
        assert_eq!(actual.node, node);
        assert_eq!(actual.age, ((rev - 1) % 4) as u8);
        let (reads, size) = restart(&media, &p).unwrap();
        assert_eq!(reads, if actual.age == 0 { 1 } else { 2 });
        assert_eq!(size, actual.records().map(|b| b.bytes).sum::<u64>());
        if let Some(old) = &previous {
            assert!(old.records().all(|b| b.id != p.id));
            if actual.age == 0 {
                // Prove old references have been withdrawn, not just ignored
                // by a warm reader that retained the previous image.
                for b in old.records() {
                    media.remove(&b.id).unwrap();
                }
                retired += 1;
            }
        }
        assert_eq!(open(&media, DOMAIN, &p, None).unwrap().node, node);
        assert!(media.len() <= 3);
        previous = Some(actual);
    }
    assert_eq!(retired, 8);
}

#[test]
fn a_valid_old_page_cannot_replace_the_pinned_base() {
    let mut media = Media::new();
    let (base, bytes) = propose(DOMAIN, 0, 1, &leaf(1), None).unwrap();
    overwrite(&mut media, base.id, &bytes);
    let full = open(&media, DOMAIN, &base, None).unwrap();
    let (patch, edit) = propose(DOMAIN, 0, 2, &leaf(2), Some(&full)).unwrap();
    overwrite(&mut media, patch.id, &edit);
    assert_eq!(restart(&media, &patch).unwrap().0, 2);
    let (_, stale) = propose(DOMAIN, 0, 1, &leaf(99), None).unwrap();
    overwrite(&mut media, base.id, &stale);
    assert!(restart(&media, &patch).is_err());
    media.remove(&base.id);
    assert!(open(&media, DOMAIN, &patch, None).is_err());
    assert!(restart(&media, &patch).is_err());
    overwrite(&mut media, base.id, &bytes);
    media.get_mut(&patch.id).unwrap()[0] ^= 1;
    assert!(restart(&media, &patch).is_err());
    overwrite(&mut media, patch.id, &edit);
    let mut nested = vec![2];
    put_pin(&mut nested, &patch).unwrap();
    nested.extend(super::recipe::encode(&leaf(2), &leaf(3)).unwrap());
    let (pin, bad) = frame(DOMAIN, 3, 2, nested).unwrap();
    overwrite(&mut media, pin.id, &bad);
    assert!(open(&media, DOMAIN, &pin, None).is_err());
    assert!(restart(&media, &pin).is_err());
}

#[test]
fn last_triple_and_first_excluded_pair() {
    let (p, bytes) = propose(DOMAIN, HOMES - 1, 1, &leaf(1), None).unwrap();
    assert_eq!(p.id, u64::MAX - 3);
    let mut media = Media::from([(p.id, bytes)]);
    let full = open(&media, DOMAIN, &p, None).unwrap();
    let (second, raw) = propose(DOMAIN, HOMES - 1, 2, &leaf(2), Some(&full)).unwrap();
    overwrite(&mut media, second.id, &raw);
    let patch = open(&media, DOMAIN, &second, None).unwrap();
    let (last, raw) = propose(DOMAIN, HOMES - 1, 3, &leaf(3), Some(&patch)).unwrap();
    assert_eq!(last.id, u64::MAX - 1);
    overwrite(&mut media, last.id, &raw);
    assert_eq!(open(&media, DOMAIN, &last, None).unwrap().node, leaf(3));
    assert!(propose(DOMAIN, HOMES, 4, &leaf(4), None).is_err());
}

#[test]
fn a_hot_key_and_new_keys_cross_real_splits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hot");
    let mut db = Engine::create_with_index(Layout::local(&path), IndexLayout::Paired).unwrap();
    db.disk.capture = Some(Capture::default());
    let mut model = Model::default();
    let mut audit = Audit::default();
    let mut meter = Meter::default();
    let mut first = None;
    for i in 1..=64 {
        let pin = db.pin("main", None).unwrap();
        let request = TransactionRequest {
            request_id: format!("h/{i}"),
            conditions: vec![],
            mutations: ["hot".into(), format!("other/{:02}", (i * 31) % 67)]
                .into_iter()
                .map(|entity| Mutation {
                    entity,
                    event_time: Some(-i),
                    operation: Operation::Put {
                        payload: format!("value {i}"),
                    },
                })
                .collect(),
        };
        let result = db.transact(&pin, &request).unwrap();
        assert_eq!(result.events.len(), 2);
        if i == 1 {
            first = Some(result.events[0].clone());
        }
        let trace = std::mem::take(db.disk.capture.as_mut().unwrap());
        model.replay(&db.head, &trace, &mut meter, &mut audit);
    }
    assert!(db.info().unwrap().heights.iter().all(|&h| h >= 2));
    audit.complete(&model, &db.head, &mut meter);
    drop(db);
    let mut db = Engine::open(&path).unwrap();
    let early = db.pin("main", Some(1)).unwrap();
    assert_eq!(db.get(&early, "hot").unwrap(), first);
    let end = db.pin("main", None).unwrap();
    assert_eq!(
        db.get(&end, "hot").unwrap().unwrap().operation,
        Operation::Put {
            payload: "value 64".into()
        }
    );
}
