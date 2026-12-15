//! Group repair against two verified helpers, including a withheld pair.
use super::{healthy, member, move_members, ready, sample, serve};
use crate::support::*;
use qoredb::{CodeRepairOptions, TierReadMode};

#[test]
fn coded_repair_rebuilds_one_group_from_two_helpers_and_honours_withhold() {
    let dir = sample(32);
    let root = dir.path();
    let (db, code) = (root.join("db"), root.join("code"));
    let mut server = serve(root, false, TierReadMode::Frame, false).unwrap();
    let mut c = server.client();
    ready(&mut c, 32);
    healthy(&mut c, 32);
    let sealed = c.tier_code().unwrap();
    let pin = c.pin("main", None).unwrap();
    let feed = c.feed(&pin, 0, PageLimits::default()).unwrap();
    let retried = c.commit(&request("w0", mutation(0))).unwrap();
    server.stop();

    // Lose one whole group: one assigned piece per range disappears.
    let group = 1u8;
    for index in 2 * group as usize..2 * group as usize + 2 {
        for entry in fs::read_dir(member(root, index)).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
    }
    let mut after = 0;
    let mut pages = 0;
    let mut created = 0;
    let mut report;
    loop {
        let request = CodeRepairOptions {
            after,
            ranges: 2,
            group: Some(group),
            withhold: None,
            source_dir: None,
        };
        report = Store::repair_code(&db, StoreOptions::default(), &code, request).unwrap();
        assert_eq!(report.group, Some(group));
        assert_eq!(report.withhold, None);
        assert_eq!(report.store_id, sealed.store_id);
        assert_eq!(
            (report.head, report.external_through, report.external_ranges),
            (32, 32, 8)
        );
        assert_eq!(report.external_bytes, sealed.external_bytes);
        assert!(report.scanned_ranges >= 1 && report.scanned_ranges <= 2);
        assert!(report.shard_bytes > 0);
        assert_eq!(report.source_read_bytes, 0);
        assert!(report.pair_checks > 0);
        assert!(report.pair_checks >= report.scanned_ranges);
        assert_eq!(report.pair_rejections, 0);
        // The bound: two helper shards are read, one is written and verified.
        let first = &report.members[2 * group as usize];
        let second = &report.members[2 * group as usize + 1];
        assert_eq!(
            (
                first.read_bytes + second.read_bytes,
                first.created + second.created
            ),
            (0, report.scanned_ranges)
        );
        assert_eq!(
            first.written_bytes + second.written_bytes,
            report.shard_bytes
        );
        assert_eq!(
            first.readback_bytes + second.readback_bytes,
            report.shard_bytes
        );
        assert_eq!(
            report
                .members
                .iter()
                .map(|member| member.read_bytes)
                .sum::<u64>(),
            2 * report.shard_bytes
        );
        assert_eq!(
            report
                .members
                .iter()
                .map(|member| member.written_bytes)
                .sum::<u64>(),
            report.shard_bytes
        );
        created += first.created + second.created;
        let Some(next) = report.next else { break };
        assert!(next > after);
        after = next;
        pages += 1;
        assert!(pages <= 8);
    }
    assert_eq!((report.through, created), (32, 8));

    // The repaired store reopens, answers, and still serves the pinned history.
    let reopened = Store::open_code(&db, StoreOptions::default(), &code).unwrap();
    let state = reopened.tier_code().unwrap();
    assert_eq!((state.head, state.external_through), (32, 32));
    assert_eq!(state.shards, 4);
    assert_eq!(state.available_mask, 255);
    drop(reopened);
    let mut served = serve(root, false, TierReadMode::Frame, false).unwrap();
    let mut c = served.client();
    assert_eq!(
        c.feed(&pin, 0, PageLimits::default()).unwrap().items,
        feed.items
    );
    assert_latest(&mut c, &pin, 32);
    assert_eq!(c.commit(&request("w0", mutation(0))).unwrap(), retried);
    served.stop();

    // A withheld pair must be offline; a second absence is refused.
    for request in [
        CodeRepairOptions {
            group: Some(4),
            ..Default::default()
        },
        CodeRepairOptions {
            ranges: 0,
            ..Default::default()
        },
        CodeRepairOptions {
            after: 1,
            ..Default::default()
        },
        CodeRepairOptions {
            group: Some(group),
            withhold: Some(group),
            ..Default::default()
        },
    ] {
        assert!(Store::repair_code(&db, StoreOptions::default(), &code, request).is_err());
    }
    let withheld = 2u8;
    let offline = 3 << (2 * withheld);
    move_members(root, offline, true);
    assert!(
        Store::repair_code(
            &db,
            StoreOptions::default(),
            &code,
            CodeRepairOptions::default()
        )
        .is_err(),
        "every group outside a withheld pair is required"
    );
    move_members(root, 3 << (2 * 3), true);
    assert!(
        Store::repair_code(
            &db,
            StoreOptions::default(),
            &code,
            CodeRepairOptions {
                group: Some(group),
                withhold: Some(withheld),
                ranges: 4,
                ..Default::default()
            }
        )
        .is_err(),
        "a second absent directory cannot be skipped"
    );
    move_members(root, 3 << (2 * 3), false);
    report = Store::repair_code(
        &db,
        StoreOptions::default(),
        &code,
        CodeRepairOptions {
            group: Some(group),
            withhold: Some(withheld),
            ranges: 4,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        (report.group, report.withhold),
        (Some(group), Some(withheld))
    );
    assert_eq!((report.scanned_ranges, report.through), (4, 16));
    assert!(report.shard_bytes > 0);
    let skipped: u64 = report.members[2 * withheld as usize..2 * withheld as usize + 2]
        .iter()
        .map(|member| member.read_bytes)
        .sum();
    assert_eq!(skipped, 0);
    let helpers: Vec<u64> = [0usize, 3]
        .iter()
        .map(|&pair| report.members[2 * pair].read_bytes + report.members[2 * pair + 1].read_bytes)
        .collect();
    assert!(helpers.iter().all(|bytes| *bytes <= report.shard_bytes));
    assert!(helpers.iter().sum::<u64>() <= 2 * report.shard_bytes);
    assert!(report.pair_checks > 0);
    assert_eq!(
        report
            .members
            .iter()
            .map(|member| member.written_bytes)
            .sum::<u64>(),
        0,
        "the verified target is not rewritten"
    );
    move_members(root, offline, false);
}
