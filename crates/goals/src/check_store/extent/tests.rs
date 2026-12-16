//! The grouped extent model is derived, never copied from a reply.
use super::charge::{self, Sheet, Sweep};
use super::report::{Layout, Workers};
use super::{Observation, WIDTH, batch, lanes, validate, width};
use crate::check_store::placement::{self, RANGES};
use crate::check_store::scrub::{MemberWork, Phase, Status, Work};

const STORE: [u8; 16] = [0x5a; 16];

fn work(charge: charge::Charge) -> Work {
    Work {
        scanned_ranges: charge.scanned_ranges,
        shard_bytes: charge.shard_bytes,
        record_bytes: charge.record_bytes,
        route_bytes: charge.route_bytes,
        pair_checks: charge.pair_checks,
        pair_rejections: charge.pair_rejections,
        members: charge.members,
        work_us: charge.scanned_ranges / 4 * 40,
        max_work_us: 40,
    }
}

fn empty() -> Work {
    Work {
        members: [MemberWork::default(); charge::MEMBERS],
        ..Work::default()
    }
}

fn status(bytes: u64, phase: Phase, passes: u64, verified: u64, work: Work) -> Status {
    Status {
        store_id: STORE,
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: bytes,
        interval_ms: Some(super::INTERVAL_MS),
        phase,
        held_group: None,
        target_through: RANGES,
        target_ranges: RANGES,
        through: RANGES,
        ranges: RANGES,
        passes,
        verified_through: verified,
        verified_ranges: verified,
        work,
        return_work: empty(),
    }
}

#[test]
fn the_sheet_groups_five_five_five_one_without_rounding_bytes() {
    let objects = placement::seed::objects(STORE).expect("fixture objects");
    let sheet = Sheet::derive(&objects, WIDTH).expect("sheet");
    assert_eq!(sheet.counts, [5, 5, 5, 1]);
    assert_eq!(
        sheet.originals.iter().sum::<u64>(),
        objects.iter().map(|o| o.length).sum::<u64>()
    );
    assert_eq!(
        sheet.files(),
        (0..4)
            .map(|e| (0..8).filter(|s| sheet.pieces[e][*s] > 0).count() as u64)
            .sum::<u64>()
    );
    assert!((4 * 4..=8 * 4).contains(&sheet.files()));
    let halves: u64 = objects.iter().map(|o| o.length.div_ceil(2)).sum();
    assert_eq!(sheet.coded_bytes(), 4 * halves);
    let mut total = 0;
    for extent in 0..sheet.counts.len() {
        for slot in 0..charge::MEMBERS {
            if sheet.pieces[extent][slot] > 0 {
                assert!(sheet.bytes[extent][slot] >= sheet.pieces[extent][slot]);
                total += sheet.bytes[extent][slot];
            }
        }
    }
    assert_eq!(total, sheet.coded_bytes());
    assert!(sheet.max_extent_bytes() >= sheet.originals[0]);
}

#[test]
fn every_sweep_shape_is_charged_exactly_from_the_objects() {
    let objects = placement::seed::objects(STORE).expect("fixture objects");
    let sheet = Sheet::derive(&objects, WIDTH).expect("sheet");
    let halves: u64 = objects.iter().map(|o| o.length.div_ceil(2)).sum();
    let healthy = charge::charge(
        &objects,
        WIDTH,
        Sweep::Healthy {
            sweeps: 1,
            damage: None,
        },
    )
    .expect("healthy charge");
    assert_eq!(healthy.scanned_ranges, RANGES);
    assert_eq!(healthy.pair_checks, RANGES);
    assert_eq!(healthy.pair_rejections, 0);
    assert_eq!(healthy.shard_bytes, halves);
    assert_eq!(healthy.record_bytes, 228 * RANGES);
    assert_eq!(healthy.route_bytes, 2 * 296);
    assert_eq!(
        healthy.members.iter().map(|m| m.checked).sum::<u64>(),
        4 * RANGES
    );
    assert_eq!(
        healthy.members.iter().map(|m| m.read_bytes).sum::<u64>(),
        sheet.coded_bytes()
    );

    let withheld = charge::charge(
        &objects,
        WIDTH,
        Sweep::Withheld {
            withheld: super::HELD,
            emptied: super::EMPTIED,
        },
    )
    .expect("withheld charge");
    let group = |slot: usize| slot / 2 == usize::from(super::EMPTIED);
    let created: u64 = (0..charge::MEMBERS)
        .filter(|s| group(*s))
        .map(|s| withheld.members[s].created)
        .sum();
    let written: u64 = (0..charge::MEMBERS)
        .filter(|s| group(*s))
        .map(|s| withheld.members[s].written_bytes)
        .sum();
    let files = sheet
        .pieces
        .iter()
        .map(|row| {
            (0..charge::MEMBERS)
                .filter(|s| group(*s) && row[*s] > 0)
                .count() as u64
        })
        .sum::<u64>();
    assert_eq!(created, files);
    assert_eq!(
        written,
        (0..charge::MEMBERS)
            .filter(|s| group(*s))
            .map(|s| sheet.bytes.iter().map(|row| row[s]).sum::<u64>())
            .sum::<u64>()
    );
    assert_eq!(
        withheld.members.iter().map(|m| m.missing).sum::<u64>(),
        RANGES
    );
    assert_eq!(
        withheld.members.iter().map(|m| m.checked).sum::<u64>(),
        3 * RANGES
    );

    let returned = charge::charge(
        &objects,
        WIDTH,
        Sweep::Returned {
            returned: super::HELD,
        },
    )
    .expect("return charge");
    assert_eq!(
        returned.members.iter().map(|m| m.checked).sum::<u64>(),
        2 * RANGES
    );
    assert_eq!(
        returned.members.iter().map(|m| m.read_bytes).sum::<u64>(),
        2 * halves
    );
    assert_eq!(returned.shard_bytes, halves);
    assert!(
        returned
            .members
            .iter()
            .all(|m| m.missing == 0 && m.created == 0 && m.written_bytes == 0)
    );
}

#[test]
fn a_tampered_file_charge_names_the_one_piece_and_its_pair() {
    let objects = placement::seed::objects(STORE).expect("fixture objects");
    let sheet = Sheet::derive(&objects, WIDTH).expect("sheet");
    let (slot, _, bytes) = sheet.first_file(0).expect("first file");
    let damaged = charge::charge(
        &objects,
        WIDTH,
        Sweep::Healthy {
            sweeps: 1,
            damage: Some((0, slot)),
        },
    )
    .expect("damaged charge");
    assert_eq!(damaged.members[slot].damaged, 1);
    assert_eq!(damaged.members[slot].repaired, 1);
    assert_eq!(damaged.members[slot].written_bytes, bytes);
    assert_eq!(damaged.members[slot].readback_bytes, bytes);
    let (_, role) = Sheet::first_piece(&objects, &sheet.counts, 0, slot).expect("first piece");
    let (checks, rejected) = Sheet::rejections(role);
    assert_eq!(damaged.pair_checks, RANGES + checks);
    assert_eq!(damaged.pair_rejections, rejected);
    assert!(rejected <= 3);
}

#[test]
fn forged_sweep_counts_are_refused_by_bounded_arithmetic() {
    let objects = placement::seed::objects(STORE).expect("fixture objects");
    assert!(
        charge::charge(
            &objects,
            WIDTH,
            Sweep::Healthy {
                sweeps: 65,
                damage: None,
            }
        )
        .is_err()
    );
    assert!(
        charge::charge(
            &objects,
            WIDTH,
            Sweep::Healthy {
                sweeps: 0,
                damage: None
            }
        )
        .is_err()
    );
    assert!(charge::charge(&objects, 1, Sweep::Returned { returned: 0 }).is_err());
    assert!(charge::charge(&objects, 257, Sweep::Returned { returned: 0 }).is_err());
    let mut short = objects.clone();
    short.pop();
    assert!(Sheet::derive(&short, WIDTH).is_err());
    assert!(!width(1) && width(2) && width(256) && !width(257));
    assert!(batch(1) && batch(256) && !batch(0));
    assert!(lanes(4, 4) && !lanes(4, 5) && !lanes(8, 9));
}

#[test]
fn a_layout_and_a_worker_record_keep_their_own_bounds() {
    let portable = Layout::portable(STORE);
    assert_eq!(portable.head, RANGES);
    assert!(portable.check().is_ok());
    let mut durable = portable;
    durable.external_through = RANGES;
    durable.external_ranges = RANGES;
    durable.external_bytes = 11_454;
    durable.width = WIDTH;
    durable.durable = true;
    durable.marker_bytes = super::MARKER_BYTES;
    durable.extents = 4;
    durable.files = 26;
    durable.coded_bytes = 22_940;
    durable.reference_bytes = 76 * RANGES;
    assert!(durable.check().is_ok());
    let mut bad = durable;
    bad.files = 8 * bad.extents + 1;
    assert!(bad.check().is_err());
    let mut marked = portable;
    marked.marker_bytes = 64;
    assert!(marked.check().is_err());
    let workers = Workers {
        store_id: STORE,
        head: RANGES,
        transfers: 4,
        max_transfer_ranges: 5,
        max_transfer_bytes: 4000,
        scrub_batch: 2,
        scrub_lanes: 2,
        turns: 2,
        units: 4,
        max_batch_units: 2,
        max_live_lanes: 2,
        max_batch_bytes: 8000,
        scrub_us: 40,
        max_scrub_us: 30,
    };
    assert!(workers.check().is_ok());
    assert!(!workers.quiet() && !workers.idle());
    let mut bad = workers;
    bad.units = 9;
    assert!(bad.check().is_err());
    let mut bad = workers;
    bad.max_live_lanes = 1;
    assert!(bad.check().is_err());
    let mut idle = workers;
    idle.transfers = 0;
    idle.max_transfer_ranges = 0;
    idle.max_transfer_bytes = 0;
    idle.scrub_batch = 0;
    idle.scrub_lanes = 0;
    idle.turns = 0;
    idle.units = 0;
    idle.max_batch_units = 0;
    idle.max_live_lanes = 0;
    idle.max_batch_bytes = 0;
    idle.scrub_us = 0;
    idle.max_scrub_us = 0;
    assert!(idle.check().is_ok() && idle.idle() && idle.quiet());
}

/// The one observation every recording test replays.
pub(crate) fn fixture() -> Observation {
    let objects = placement::seed::objects(STORE).expect("fixture objects");
    let sheet = Sheet::derive(&objects, WIDTH).expect("sheet");
    let bytes: u64 = objects.iter().map(|object| object.length).sum();
    let (slot, _, _) = sheet.first_file(0).expect("first file");
    let healthy = |sweeps| {
        work(
            charge::charge(
                &objects,
                WIDTH,
                Sweep::Healthy {
                    sweeps,
                    damage: None,
                },
            )
            .expect("charge"),
        )
    };
    let held = {
        let mut status = status(
            bytes,
            Phase::Waiting,
            0,
            0,
            work(
                charge::charge(
                    &objects,
                    WIDTH,
                    Sweep::Withheld {
                        withheld: super::HELD,
                        emptied: super::EMPTIED,
                    },
                )
                .expect("charge"),
            ),
        );
        status.held_group = Some(super::HELD);
        status
    };
    let complete = {
        let mut status = status(bytes, Phase::Complete, 1, RANGES, held.work);
        status.held_group = Some(super::HELD);
        status.return_work = work(
            charge::charge(
                &objects,
                WIDTH,
                Sweep::Returned {
                    returned: super::HELD,
                },
            )
            .expect("charge"),
        );
        status
    };
    let grouped = super::observation::layout(STORE, RANGES, RANGES, bytes, WIDTH, &sheet);
    let legacy = super::observation::layout(STORE, RANGES, RANGES, bytes, 0, &sheet);
    let transferring = |transfers, ranges, bytes| Workers {
        store_id: STORE,
        head: RANGES,
        transfers,
        max_transfer_ranges: ranges,
        max_transfer_bytes: bytes,
        scrub_batch: 0,
        scrub_lanes: 0,
        turns: 0,
        units: 0,
        max_batch_units: 0,
        max_live_lanes: 0,
        max_batch_bytes: 0,
        scrub_us: 0,
        max_scrub_us: 0,
    };
    let mut idle = transferring(0, 0, 0);
    idle.scrub_batch = 0;
    Observation {
        objects: objects.clone(),
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        external_bytes: bytes,
        width: WIDTH,
        counts: sheet.counts.clone(),
        files: sheet.files(),
        coded_bytes: sheet.coded_bytes(),
        marker_bytes: super::MARKER_BYTES,
        reference_bytes: 76 * RANGES,
        record_bytes: 228 * RANGES,
        legacy,
        legacy_workers: transferring(
            RANGES,
            1,
            objects.iter().map(|o| o.length).max().unwrap_or(0),
        ),
        layout: grouped,
        layout_workers: transferring(4, 5, sheet.max_extent_bytes()),
        offline: grouped,
        restarted: grouped,
        restarted_workers: idle,
        restored: Layout::portable(STORE),
        healthy: status(bytes, Phase::Scanning, 2, RANGES, healthy(2)),
        repaired: status(
            bytes,
            Phase::Scanning,
            1,
            RANGES,
            work(
                charge::charge(
                    &objects,
                    WIDTH,
                    Sweep::Healthy {
                        sweeps: 1,
                        damage: Some((0, slot)),
                    },
                )
                .expect("charge"),
            ),
        ),
        repaired_extent: 0,
        repaired_slot: slot as u8,
        held,
        emptied_group: super::EMPTIED,
        complete,
        degraded_mask: !(3 << (2 * super::HELD)),
        parallel: status(bytes, Phase::Scanning, 2, RANGES, healthy(2)),
        parallel_workers: Workers {
            scrub_batch: super::BATCH,
            scrub_lanes: super::LANES,
            transfers: 0,
            turns: 4,
            units: 8,
            max_batch_units: 2,
            max_live_lanes: 2,
            max_batch_bytes: sheet
                .originals
                .chunks(2)
                .map(|s| s.iter().sum())
                .max()
                .unwrap(),
            scrub_us: 40,
            max_scrub_us: 30,
            ..idle
        },
        names: sheet.files(),
        statuses: super::STATUSES,
        answers: super::ANSWERS,
        degraded_answers: RANGES,
        restored_answers: RANGES,
        refusals: super::REFUSALS,
        conflicts: super::CONFLICTS,
        malformed: super::MALFORMED,
    }
}

#[test]
fn the_recorded_observation_validates_and_every_changed_field_does_not() {
    let observation = fixture();
    validate(true, Some(observation.clone())).expect("fixture validates");
    validate(true, None).expect_err("a passing audit needs its observation");
    validate(false, Some(observation.clone())).expect_err("a failed audit may not record one");

    type Mutation = Box<dyn Fn(&mut Observation)>;
    let mutations: Vec<Mutation> = vec![
        Box::new(|o| o.healthy.passes = 3),
        Box::new(|o| o.width = 4),
        Box::new(|o| o.counts = vec![4, 4, 4, 4]),
        Box::new(|o| o.files += 1),
        Box::new(|o| o.coded_bytes += 4),
        Box::new(|o| o.marker_bytes = 0),
        Box::new(|o| o.reference_bytes = 0),
        Box::new(|o| o.record_bytes = 76 * RANGES),
        Box::new(|o| o.objects[7].length += 1),
        Box::new(|o| o.legacy.durable = true),
        Box::new(|o| o.restarted.durable = false),
        Box::new(|o| o.restored = o.layout),
        Box::new(|o| o.layout_workers.transfers = 16),
        Box::new(|o| o.legacy_workers.max_transfer_ranges = 2),
        Box::new(|o| o.parallel_workers.scrub_lanes = 1),
        Box::new(|o| o.parallel_workers.units = 1),
        Box::new(|o| o.held.passes = 1),
        Box::new(|o| o.complete.passes = 2),
        Box::new(|o| o.degraded_mask = u8::MAX),
        Box::new(|o| o.repaired_slot = (o.repaired_slot + 1) % 8),
        Box::new(|o| o.answers -= 1),
        Box::new(|o| o.refusals += 1),
        Box::new(|o| o.statuses = 3),
    ];
    for mutate in mutations {
        let mut changed = observation.clone();
        mutate(&mut changed);
        let result = validate(true, Some(changed));
        assert!(result.is_err(), "a changed extent observation was accepted");
    }
}
