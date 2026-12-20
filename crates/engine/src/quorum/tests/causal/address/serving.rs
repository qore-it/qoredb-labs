use super::super::intersection::TraceNet;
use super::super::oracle::Oracle;
use super::super::support::*;
use super::super::*;
use super::{LAYOUT, fields_net};
use crate::VersionId;
use crate::quorum::indexed;

#[test]
fn fields_serve_escapes_duplicates_misses_effective_and_failed_verdicts() {
    let d = Domain::new();
    let net = fields_net(&d, 3, 7, 7);
    assert_eq!(native_queries(&net, 0), None);
    assert_eq!(native_queries(&net, 1), None);
    assert_eq!(native_queries(&net, 2), None);
    assert!(
        net.peers[2]
            .lock()
            .unwrap()
            .enable_online_index(Serving::Fields)
            .is_err()
    );

    let mut l = Leader::elect_layout(d.cfg, 1, net.clone(), LAYOUT).unwrap();
    let v0 = view_of(&l);
    let ids = [100u64, 101, 102, 103, 104, 105, 106, 107];
    let mut txs = l.begin_group(0, 0, &ids).unwrap();
    let escaped = "quote:\"a\"\\b\n\té";
    let dup = "dup:\"same\" \\ path";
    let json = "{\"a\":[1,2],\"s\":\"line\nbreak\"}";
    txs[0].put(10, 100, escaped).unwrap();
    l.range(&mut txs[1], 10, 12, Select::Latest).unwrap();
    txs[1].put(200, 101, "conflict failed").unwrap();
    txs[2].put(11, 100, dup).unwrap();
    txs[3].put(12, 100, dup).unwrap();
    txs[4].put(13, 100, json).unwrap();
    txs[5].insert(13, 101, "exists failed").unwrap();
    txs[6].put(14, 150, "effective boundary").unwrap();
    txs[7].put(15, 50, dup).unwrap();
    let cut = l.prepare_cut(CutMode::InlineSeal, &txs).unwrap();
    let batch = l.publish_cut(cut).unwrap();
    assert_eq!(
        batch.outcomes.iter().map(|d| d.verdict).collect::<Vec<_>>(),
        [
            Verdict::Committed,
            Verdict::Conflict,
            Verdict::Committed,
            Verdict::Committed,
            Verdict::Committed,
            Verdict::Exists,
            Verdict::Committed,
            Verdict::Committed,
        ]
    );
    assert_eq!(
        batch
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (1..=8).collect::<Vec<_>>()
    );
    let mut oracle = Oracle::new();
    oracle.apply_outcomes(0, &txs, &batch.outcomes);
    flush(&net);
    let v8 = view_of(&l);

    for (key, text) in [
        (10u8, escaped),
        (11, dup),
        (12, dup),
        (13, json),
        (14, "effective boundary"),
        (15, dup),
    ] {
        let Some(doc) = point(&l, 0, v8.clone(), key, Select::Latest).unwrap() else {
            panic!("missing selected key {key}")
        };
        assert_eq!(doc.edit, Edit::Put(text.into()));
        assert_eq!(Some(doc), oracle.expected_point(key, Select::Latest));
    }
    assert_eq!(point(&l, 0, v8.clone(), 200, Select::Latest).unwrap(), None);
    assert_eq!(point(&l, 0, v8.clone(), 99, Select::Latest).unwrap(), None);
    assert_eq!(
        point(&l, 0, v8.clone(), 10, Select::Effective(99)).unwrap(),
        None
    );
    assert_eq!(
        point(&l, 0, v8.clone(), 10, Select::Effective(100)).unwrap(),
        oracle.expected_point(10, Select::Effective(100))
    );
    assert_eq!(
        point(&l, 0, v8.clone(), 14, Select::Effective(149)).unwrap(),
        None
    );
    assert_eq!(
        point(&l, 0, v8.clone(), 14, Select::Effective(150)).unwrap(),
        oracle.expected_point(14, Select::Effective(150))
    );
    assert_eq!(
        point(&l, 0, v8.clone(), 99, Select::Effective(999)).unwrap(),
        None
    );

    let Answer::Feed(feed) = l.read(0, Read::Follow(v0.clone(), v8.clone(), 8)).unwrap() else {
        panic!("follow")
    };
    assert!(feed.next.is_none());
    assert_eq!(feed.items, oracle.expected_feed(0, 8));
    assert_eq!(
        feed.items.iter().map(|d| d.request).collect::<Vec<_>>(),
        vec![ids[0], ids[2], ids[3], ids[4], ids[6], ids[7]]
    );
    let changes: Vec<_> = feed.items.iter().flat_map(|d| &d.changes).collect();
    assert_eq!(
        changes
            .iter()
            .filter(|c| c.edit == Edit::Put(escaped.into()))
            .count(),
        1
    );
    assert_eq!(
        changes
            .iter()
            .filter(|c| c.edit == Edit::Put(dup.into()))
            .map(|c| c.key)
            .collect::<Vec<_>>(),
        vec![11, 12, 15]
    );
    assert!(changes.iter().all(|c| c.key != 200));
}

#[test]
fn fields_audit_q69_slices_counts_and_covered_activation() {
    let d = Domain::new();
    let base = fields_net(&d, 3, 7, 7);
    let (traced, trace) = TraceNet::new(base.clone());
    let mut l = Leader::elect_layout(d.cfg, 1, traced, LAYOUT).unwrap();
    trace.start();
    let first = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let batch = publish_checked(&mut l, &first, 1);
    let mut oracle = Oracle::new();
    oracle.apply_outcomes(0, &first, &batch.outcomes);
    flush(&base);
    let v8 = view_of(&l);
    let second = window(&l, [200, 201, 202, 203, 204, 205, 206, 207], 30, 1);
    let batch = publish_checked(&mut l, &second, 9);
    oracle.apply_outcomes(0, &second, &batch.outcomes);
    flush(&base);
    let v16 = view_of(&l);
    trace.stop();

    let images = [trace.image(d.cfg, 1, 0), trace.image(d.cfg, 1, 1)];
    assert_eq!(images[0].records, images[1].records);
    assert_eq!(images[0].anchor, images[1].anchor);
    for (member, image) in images.iter().enumerate() {
        let node = base.peers[member].lock().unwrap();
        let audit = node.audit_vote_layout(image, true).unwrap();
        assert_eq!(audit.member, member as u8);
        assert_eq!(audit.values, 16);
        assert!(audit.input_bytes > 0);
        assert_eq!(audit.payload_bytes, audit.input_bytes + 71 * 16);
        assert!(matches!(
            node.audit_vote_layout(image, false),
            Err(Failure::Corrupt)
        ));
        let tables = node.audit_fields().unwrap();
        assert_eq!(tables.len(), 2);
        assert!(tables.iter().all(|t| t.len() == 8));
        let stamps = node.audit_online_index(image).unwrap();
        assert_eq!(stamps.len(), 2);
        assert_eq!(stamps[0].member, member as u8);
        assert_eq!(
            (stamps[0].applied_through, stamps[1].applied_through),
            (8, 16)
        );
        assert_eq!((stamps[0].points, stamps[0].follows), (0, 0));
        assert_eq!((stamps[1].points, stamps[1].follows), (0, 0));
        assert!(
            stamps
                .iter()
                .all(|s| s.body_bytes > 0 && s.record_sha256.len() == 64)
        );
    }

    let stamp = |member: usize, image: &indexed::Image| -> Vec<indexed::Stamp> {
        base.peers[member]
            .lock()
            .unwrap()
            .audit_online_index(image)
            .unwrap()
    };
    for key in (10u8..18).chain(30u8..38) {
        assert_eq!(
            point(&l, 0, v16.clone(), key, Select::Latest).unwrap(),
            oracle.expected_point(key, Select::Latest)
        );
    }
    let covered = stamp(0, &images[0]);
    assert_eq!((covered[0].points, covered[1].points), (8, 8));
    assert_eq!((covered[0].follows, covered[1].follows), (0, 0));
    assert!(covered[0].point_bytes > 0 && covered[1].point_bytes > 0);

    assert_eq!(point(&l, 0, v16.clone(), 99, Select::Latest).unwrap(), None);
    assert_eq!(
        point(&l, 0, v16.clone(), 10, Select::Effective(99)).unwrap(),
        None
    );
    let misses = stamp(0, &images[0]);
    assert_eq!((misses[0].points, misses[1].points), (9, 9));
    assert_eq!(
        (misses[0].point_bytes, misses[1].point_bytes),
        (covered[0].point_bytes, covered[1].point_bytes)
    );
    assert_eq!(
        point(&l, 0, v16.clone(), 14, Select::Effective(104)).unwrap(),
        oracle.expected_point(14, Select::Effective(104))
    );
    assert_eq!(
        point(&l, 0, v16.clone(), 30, Select::Effective(199)).unwrap(),
        None
    );
    assert_eq!(
        point(&l, 0, v16.clone(), 30, Select::Effective(200)).unwrap(),
        oracle.expected_point(30, Select::Effective(200))
    );
    let effective = stamp(0, &images[0]);
    assert_eq!((effective[0].points, effective[1].points), (10, 11));
    assert!(effective[0].point_bytes > misses[0].point_bytes);
    assert!(effective[1].point_bytes > misses[1].point_bytes);

    let Answer::Feed(feed) = l.read(0, Read::Follow(v8.clone(), v16.clone(), 8)).unwrap() else {
        panic!("follow")
    };
    assert!(feed.next.is_none());
    assert_eq!(feed.items, oracle.expected_feed(8, 16));
    let done = stamp(0, &images[0]);
    assert_eq!((done[0].points, done[1].points), (10, 11));
    assert_eq!((done[0].follows, done[1].follows), (0, 1));
    assert_eq!(done[0].follow_bytes, 0);
    assert!(done[1].follow_bytes > 0);
}

#[test]
fn fields_retire_on_overwrite_while_pinned_old_reader_keeps_exact_history() {
    let d = Domain::new();
    let net = fields_net(&d, 3, 7, 7);
    let (traced, trace) = TraceNet::new(net.clone());
    let mut l = Leader::elect_layout(d.cfg, 1, traced, LAYOUT).unwrap();
    trace.start();
    let first = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
    let batch = publish_checked(&mut l, &first, 1);
    trace.stop();
    let mut oracle = Oracle::new();
    oracle.apply_outcomes(0, &first, &batch.outcomes);
    let o8 = oracle.clone();
    flush(&net);
    let image = trace.image(d.cfg, 1, 0);
    let v8 = view_of(&l);
    assert_eq!(
        point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
        o8.expected_point(10, Select::Latest)
    );
    assert_eq!(
        net.peers[0].lock().unwrap().audit_fields().unwrap().len(),
        1
    );
    assert_eq!(
        net.peers[0]
            .lock()
            .unwrap()
            .audit_online_index(&image)
            .unwrap()
            .len(),
        1
    );

    let ids = [200u64, 201, 202, 203, 204, 205, 206, 207];
    let mut second = l.begin_group(0, 0, &ids).unwrap();
    second[0].put(10, 900, "overwrite \"omega\"\n").unwrap();
    for i in 1..8 {
        second[i]
            .put(30 + i as u8, 900 + i as i64, TEXTS[1][i])
            .unwrap();
    }
    let cut = l.prepare_cut(CutMode::InlineSeal, &second).unwrap();
    let batch = l.publish_cut(cut).unwrap();
    assert_eq!(
        batch
            .outcomes
            .iter()
            .map(|d| d.receipt.sequence)
            .collect::<Vec<_>>(),
        (9..=16).collect::<Vec<_>>()
    );
    assert!(
        batch
            .outcomes
            .iter()
            .all(|d| d.verdict == Verdict::Committed)
    );
    oracle.apply_outcomes(0, &second, &batch.outcomes);
    flush(&net);

    for member in 0..2 {
        let node = net.peers[member].lock().unwrap();
        assert!(matches!(
            node.audit_online_index(&image),
            Err(Failure::Unavailable)
        ));
        assert!(matches!(node.audit_fields(), Err(Failure::Unavailable)));
    }
    let v16 = view_of(&l);
    let now = point(&l, 0, v16.clone(), 10, Select::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(now.edit, Edit::Put("overwrite \"omega\"\n".into()));
    assert_eq!(
        now.id,
        VersionId {
            transaction: 9,
            ordinal: 0
        }
    );
    assert_eq!(
        now.previous,
        Some(VersionId {
            transaction: 1,
            ordinal: 0,
        })
    );
    assert_eq!(Some(now), oracle.expected_point(10, Select::Latest));

    assert_eq!(
        point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
        o8.expected_point(10, Select::Latest)
    );
    assert_eq!(point(&l, 0, v8.clone(), 30, Select::Latest).unwrap(), None);
    let h8 = at_cut(&l, 0, 0, 8);
    assert_eq!(
        point(&l, 0, h8, 10, Select::Latest).unwrap(),
        o8.expected_point(10, Select::Latest)
    );
    let Answer::Feed(feed) = l.read(0, Read::Follow(v8, v16, 8)).unwrap() else {
        panic!("follow")
    };
    assert_eq!(feed.items, oracle.expected_feed(8, 16));
    drop(l);
    drop(net);
    let mut reopened = d.open(0);
    assert!(reopened.enable_online_index(Serving::Fields).is_err());
}
