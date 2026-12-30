use super::{
    cold::{self, Cold},
    history::History,
    index::{self, PREFIX, Scope},
    oracle::Oracle,
    queries,
    read::*,
    tape::{self, Seal, Work},
};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
};

fn transfer(path: &Path, dest: &Path) -> u64 {
    assert!(!dest.exists());
    let bytes = fs::copy(path, dest).unwrap();
    File::open(dest).unwrap().sync_all().unwrap();
    File::open(dest.parent().unwrap())
        .unwrap()
        .sync_all()
        .unwrap();
    assert_eq!(fs::read(path).unwrap(), fs::read(dest).unwrap());
    bytes
}

fn copy_charges(bytes: u64) -> Value {
    json!({"source_read":bytes,"transfer":bytes,"target_write":bytes,
        "source_compare":bytes,"target_compare":bytes})
}

fn publication_charges(bytes: usize) -> Value {
    // NEXT is read after writing and before rename. ACTIVE is read after.
    json!({"two_home_writes":bytes,"readback":3*bytes,"file_syncs":2,"directory_syncs":2})
}

// Explicit cut publication, not an inference from file presence.
fn publish(plan: &Selection, homes: [&Path; 2]) -> usize {
    let bytes = homes.iter().map(|dir| plan.stage(dir)).sum();
    for dir in homes {
        plan.install(dir);
    }
    bytes
}

fn build_archive(home: &Home, dir: &Path, domain: [u8; 16]) -> (Archive, Value) {
    let mut w = Work::default();
    let hot = home.original.as_ref().unwrap();
    let original: Vec<_> = (0..PREFIX).map(|i| hot.read(i, &mut w).unwrap()).collect();
    let packets = cold::encode(&original);
    let seals: [Seal; 4] = std::array::from_fn(|z| {
        tape::write(&dir.join(format!("{z}.0")), domain, z as u8, &packets[z]).unwrap()
    });
    File::open(dir).unwrap().sync_all().unwrap();
    let sizes = seals.each_ref().map(|s| s.size);
    let verify = seals.iter().map(Seal::verify_bytes).sum::<u64>();
    let mut checked = Work::default();
    let mut mounted = 0;
    for mask in (1u8..16).filter(|v| v.count_ones() == 2) {
        let pair = Cold::open(dir, domain, &seals, [0; 4], mask).unwrap();
        mounted += pair.acquisition;
        for (i, v) in original.iter().enumerate() {
            let before = checked.packets;
            assert_eq!(&pair.read(i, &mut checked).unwrap(), v);
            assert!(matches!(checked.packets - before, 1 | 3));
        }
    }
    assert_eq!(checked.packets, 384);
    assert_eq!(mounted, 3 * verify);
    let encoded = packets.iter().flatten().map(Vec::len).sum::<usize>();
    let padded_parity = encoded - 2 * (w.body_bytes + 4 * PREFIX);
    let frame_bytes = 4 * PREFIX / cold::STRIPE * 4;
    let padding = padded_parity - frame_bytes - w.body_bytes / 3;
    assert_eq!(w.body_bytes % 3, 0);
    assert_eq!(
        encoded,
        w.body_bytes * 7 / 3 + 4 * 2 * PREFIX + frame_bytes + padding
    );
    (
        Archive {
            seals,
            locations: [0; 4],
        },
        json!({
            "source":w,"zone_sizes":sizes,"encoded_packet_bytes":encoded,
            "writer_readback":verify,"tape_overhead":sizes.iter().sum::<u64>()-encoded as u64,
            "parity_excess_over_equal_packing":padding,"length_frames":4*2*PREFIX+frame_bytes,
            "parity_bytes_including_framing":padded_parity,
            "six_pair_readback":checked,"pair_acquisition":mounted
        }),
    )
}

fn repairs(dir: &Path, home: &Home, gate: &Gate, archive: &mut Archive, lost: usize) -> Value {
    let domain = gate.scope.main.0;
    let live = 15 ^ (1 << lost);
    let expected = &archive.seals[lost];
    let mut dual = vec![];
    for helper in 0..4 {
        if helper == lost {
            continue;
        }
        let pair = Cold::open(
            dir,
            domain,
            &archive.seals,
            archive.locations,
            live ^ (1 << helper),
        )
        .unwrap();
        let path = dir.join(format!("trial-{helper}"));
        let mut work = Work::default();
        let rebuilt = pair
            .replace(lost, &path, domain, expected, &mut work)
            .unwrap();
        assert_eq!(&rebuilt, expected);
        assert_eq!(work.packets, 11 * (PREFIX / cold::STRIPE));
        assert_eq!((work.zone_packets[lost], work.zone_packets[helper]), (0, 0));
        check_sources(&work);
        fs::remove_file(path).unwrap();
        dual.push(json!({"withheld":helper,"read":work,"acquisition":pair.acquisition}));
    }
    let survivors = home.archive.as_ref().unwrap();
    let mut work = Work::default();
    let path = dir.join(format!("{lost}.1"));
    survivors
        .replace(lost, &path, domain, expected, &mut work)
        .unwrap();
    assert_eq!(work.packets, 9 * (PREFIX / cold::STRIPE));
    assert_eq!(work.zone_packets[lost], 0);
    check_sources(&work);
    File::open(dir).unwrap().sync_all().unwrap();
    archive.locations[lost] = 1;
    json!({"three_helpers":work,"two_helpers":dual,"bytes_per_rebuild":expected.size,
        "writer_readback_per_rebuild":expected.verify_bytes()})
}

fn check_sources(w: &Work) {
    assert_eq!(w.packets, w.zone_packets.iter().sum::<usize>());
    assert_eq!(w.body_bytes, w.zone_body_bytes.iter().sum::<usize>());
    assert_eq!(w.offset_bytes, 16 * w.packets);
}

fn hold(home: &Home, gate: &Gate, q: &Query, w: &mut Charges) -> Private {
    let ticket = home.resolve(gate, q, w).unwrap().unwrap();
    home.fetch(gate, ticket, w).unwrap()
}

pub(super) fn trial(h: &History, oracle: &Oracle, lost: usize) -> Value {
    let temp = tempfile::tempdir().unwrap();
    let [a, b, c, z] = ["A", "B", "C", "storage"].map(|name| {
        let path = temp.path().join(name);
        fs::create_dir(&path).unwrap();
        path
    });
    let scope = Scope {
        main: h.main.store_id,
        side: h.side.branch_id,
    };
    let (base, hot, base_bytes) = index::build(h, &a, false);
    let base_to_b = transfer(&a.join("base.idx"), &b.join("base.idx"))
        + transfer(&a.join("base.hot"), &b.join("base.hot"));
    let mut plan = Selection {
        epoch: 1,
        domain: scope.main.to_string(),
        branch: scope.side.to_string(),
        base,
        custody: Custody::Inline(hot.clone()),
        tail: None,
    };
    let mut publishes = vec![publish(&plan, [&a, &b])];
    let mut gate = Gate::initial(scope, &plan);
    let original = Home::open(&b, &z, &gate, 0).unwrap();
    let q = Query {
        side: false,
        at: 12,
        key: "r0/0001".into(),
    };
    let mut overlap = Charges::default();
    let expected = original.point(&gate, &q, &mut overlap).unwrap().unwrap();
    let pinned = hold(&original, &gate, &q, &mut overlap);
    let (mut archive, conversion) = build_archive(&original, &z, scope.main.0);
    assert!(Cold::open(&z, scope.main.0, &archive.seals, archive.locations, 1).is_err());
    plan.custody = Custody::Retained(Box::new(archive.clone()));
    plan.epoch = 2;
    publishes.push(publish(&plan, [&a, &b]));
    assert!(Home::open(&a, &z, &gate, 15).is_err());
    gate.advance(&plan);
    let retained = Home::open(&b, &z, &gate, 15).unwrap();
    let standby = Home::open(&a, &z, &gate, 15).unwrap();
    let pre_retirement_acquisition =
        original.acquired_bytes + retained.acquired_bytes + standby.acquired_bytes;
    assert!(original.finish(&gate, &pinned).is_err());
    drop(original);
    drop(standby);
    for path in [&a, &b] {
        fs::remove_file(path.join("base.hot")).unwrap();
        File::open(path).unwrap().sync_all().unwrap();
    }
    let before = overlap.cold.packets;
    assert_eq!(
        retained.rebind(&gate, &pinned, &mut overlap).unwrap(),
        expected
    );
    assert_eq!(before, overlap.cold.packets);
    drop(pinned);
    drop(retained);

    // A is absent for the suffix. No archived body is copied to C.
    let parked = temp.path().join("parked");
    fs::rename(&a, &parked).unwrap();
    let base_to_c = transfer(&b.join("base.idx"), &c.join("base.idx"));
    let (recent, tail, tail_bytes) = index::build(h, &b, true);
    let tail_to_c = transfer(&b.join("tail.idx"), &c.join("tail.idx"))
        + transfer(&b.join("tail.hot"), &c.join("tail.hot"));
    plan.tail = Some((recent.clone(), tail.clone()));
    plan.epoch = 3;
    publishes.push(publish(&plan, [&b, &c]));
    gate.advance(&plan);
    assert_eq!(fixture_bytes(h), base_bytes + tail_bytes);
    fs::rename(&parked, &a).unwrap();
    fs::remove_dir_all(&b).unwrap();
    fs::remove_file(z.join(format!("{lost}.0"))).unwrap();
    let mask = 15 ^ (1 << lost);
    assert!(Home::open(&a, &z, &gate, mask).is_err());
    assert!(Home::open(&c, &z, &gate, 15).is_err());
    let survivor = Home::open(&c, &z, &gate, mask).unwrap();
    let (answers, io) = queries(oracle, &survivor, &gate);
    check_sources(&io.cold);
    assert_eq!(io.cold.zone_packets[lost], 0);
    assert_eq!(io.cold_hits, io.cold.packets);
    assert_eq!(io.hits, io.cold_hits + io.hot.packets);
    let private = hold(&survivor, &gate, &q, &mut overlap);
    let late = survivor.resolve(&gate, &q, &mut overlap).unwrap().unwrap();
    let repairs = repairs(&z, &survivor, &gate, &mut archive, lost);

    let tail_to_a = transfer(&c.join("tail.idx"), &a.join("tail.idx"))
        + transfer(&c.join("tail.hot"), &a.join("tail.hot"));
    assert_eq!(tail_to_a, tail_to_c);
    assert_eq!(
        fs::read(a.join("base.idx")).unwrap(),
        fs::read(c.join("base.idx")).unwrap()
    );
    plan.custody = Custody::Retained(Box::new(archive.clone()));
    plan.epoch = 4;
    publishes.push(publish(&plan, [&a, &c]));
    gate.advance(&plan);
    let returned = Home::attach(&a, &z, &gate, 15, survivor.archive.as_ref()).unwrap();
    let peer = Home::open(&c, &z, &gate, 15).unwrap();
    let carried = returned.archive.as_ref().unwrap();
    assert_eq!(carried.carried, 3);
    assert_eq!(carried.acquisition, archive.seals[lost].verify_bytes());
    assert_eq!(peer.archive.as_ref().unwrap().carried, 0);
    assert_eq!(
        returned.archive.as_ref().unwrap().identity(lost),
        peer.archive.as_ref().unwrap().identity(lost)
    );
    assert!(survivor.fetch(&gate, late, &mut overlap).is_err());
    assert!(survivor.finish(&gate, &private).is_err());
    assert!(returned.finish(&gate, &private).is_err());
    let before = overlap.cold.packets;
    assert_eq!(
        returned.rebind(&gate, &private, &mut overlap).unwrap(),
        expected
    );
    assert_eq!(overlap.cold.packets, before);
    let mut altered = hold(&returned, &gate, &q, &mut overlap);
    altered.bytes[0] ^= 1;
    assert!(returned.finish(&gate, &altered).is_err());
    let waiting = hold(&returned, &gate, &q, &mut overlap);
    gate.permit(false);
    assert!(returned.finish(&gate, &waiting).is_err());
    assert!(returned.rebind(&gate, &waiting, &mut overlap).is_err());
    assert!(
        returned
            .point(
                &gate,
                &Query {
                    side: true,
                    key: "not-recorded".into(),
                    at: 3
                },
                &mut overlap
            )
            .is_err()
    );
    gate.permit(true);
    assert!(returned.rebind(&gate, &waiting, &mut overlap).is_err());
    let (rechecked, after) = queries(oracle, &returned, &gate);
    check_sources(&after.cold);
    assert_eq!(rechecked, answers);
    assert_eq!(after.cold.packets, io.cold.packets);
    assert_eq!(after.direct_payload, io.direct_payload);
    let acquired = survivor.acquired_bytes;
    let returned_acquisition = returned.acquired_bytes + peer.acquired_bytes;
    let old_cold = archive.seals.iter().map(|s| s.size).sum::<u64>();
    let readback = io.cold.body_bytes + io.cold.offset_bytes;
    let copies = base_to_c + tail_to_a;
    let handback_checks = 2 * base_to_c;
    let installations = publishes
        .into_iter()
        .map(publication_charges)
        .collect::<Vec<_>>();
    let movement = displace([&a, &c], &z, &mut gate, &mut plan, &returned, &q);
    json!({
        "lost":lost,"base_values":base_bytes,"tail_values":tail_bytes,
        "base_directory":plan.base.size,"tail_directory":recent.size,
        "base_hot_tape":hot.size,"tail_hot_tape":tail.size,"retained_bytes":old_cold,
        "per_site_ref_bytes":48*(PREFIX+recent.events),"publication":installations,
        "initial_directory_and_hot_writes":base_to_b+tail_to_c,
        "initial_hot_verification":hot.verify_bytes()+tail.verify_bytes(),
        "initial_replication":copy_charges(base_to_b+tail_to_c),
        "pre_retirement_acquisition":pre_retirement_acquisition,
        "conversion":conversion,"serving_base_to_c":base_to_c,"serving_tail_to_a":tail_to_a,
        "serving_copies":copy_charges(copies),"handback_base_comparison":handback_checks,
        "control_copies_whole_values_and_same_indexes":copy_charges(copies+hot.size),
        "acquire_after_loss":acquired,"acquire_both_after_return":returned_acquisition,
        "cold_reacquire_all":peer.archive.as_ref().unwrap().acquisition,
        "cold_reuse_three":carried.acquisition,"move_during_read":movement,
        "repairs":repairs,"checked_per_pass":answers,"split":io,"restored":after,
        "direct_storage_read_bytes":readback,"relay_extra_value_bytes":io.cold_client_bytes,
        "overlap_controls":overlap
    })
}

fn displace(
    homes: [&Path; 2],
    dir: &Path,
    gate: &mut Gate,
    plan: &mut Selection,
    original: &Home,
    q: &Query,
) -> Value {
    let mut work = Charges::default();
    let held = hold(original, gate, q, &mut work);
    let expected = original.finish(gate, &held).unwrap();
    let old = original.archive.as_ref().unwrap();
    let source = old.direct_holder(held.ordinal()).unwrap();
    let Custody::Retained(a) = &mut plan.custody else {
        unreachable!()
    };
    let previous = dir.join(format!("{source}.{}", a.locations[source]));
    let target = dir.join(format!("{source}.2"));
    let bytes = transfer(&previous, &target);
    let installed = a.seals[source].open(&target, gate.scope.main.0).unwrap();
    assert_ne!(old.identity(source), Some(installed.identity()));
    a.locations[source] = 2;
    plan.epoch += 1;
    let selection_bytes = publish(plan, homes);
    gate.advance(plan);
    fs::remove_file(&previous).unwrap();
    assert!(original.finish(gate, &held).is_err());
    let current = Home::attach(homes[0], dir, gate, 15, Some(old)).unwrap();
    let renewed = current.archive.as_ref().unwrap();
    assert_eq!(renewed.carried, 3);
    assert_eq!(renewed.identity(source), Some(installed.identity()));
    let before = work.cold.packets;
    assert_eq!(current.rebind(gate, &held, &mut work).unwrap(), expected);
    assert_eq!(before, work.cold.packets);
    let mut repeat = Charges::default();
    assert_eq!(current.point(gate, q, &mut repeat).unwrap(), Some(expected));
    assert_eq!(repeat.cold.packets, 1);
    // A digest cannot renew a lost handle, even at a byte-identical path.
    fs::rename(&target, dir.join("removed")).unwrap();
    transfer(&dir.join("removed"), &target);
    assert!(Home::attach(homes[0], dir, gate, 15, Some(renewed)).is_err());
    let remounted = Home::open(homes[0], dir, gate, 15).unwrap();
    assert_eq!(remounted.archive.as_ref().unwrap().carried, 0);
    let now = Query {
        side: false,
        key: q.key.clone(),
        at: 32,
    };
    let recent = hold(&remounted, gate, &now, &mut repeat);
    let prior = remounted.finish(gate, &recent).unwrap();
    assert_eq!(prior.version.id.transaction, 27);
    fs::remove_file(homes[0].join("tail.hot")).unwrap();
    assert!(remounted.finish(gate, &recent).is_err());
    assert!(remounted.rebind(gate, &recent, &mut repeat).is_err());
    assert!(remounted.point(gate, &now, &mut repeat).is_err());
    assert!(remounted.point(gate, q, &mut repeat).unwrap().is_some());
    assert!(Home::open(homes[0], dir, gate, 15).is_err());
    super::negatives::lost_storage(homes[1], dir, gate, q, &target);
    json!({"zone":source,"copy":copy_charges(bytes),"publication":publication_charges(selection_bytes),
        "check_before_publish":renewed.acquisition,"acquisition_after_publish":current.acquired_bytes,
        "requalified_cold_bytes":renewed.acquisition,"private_recheck":work,
        "repeat_and_missing_controls":repeat,"lost_handles_reacquire":remounted.acquired_bytes})
}

fn fixture_bytes(h: &History) -> usize {
    h.main_feed
        .iter()
        .chain(&h.side_feed)
        .flat_map(|tx| &tx.events)
        .map(|e| match &e.version.operation {
            qoredb::Operation::Delete { reason } => reason.len(),
            op => op.payload().unwrap().len(),
        })
        .sum()
}
