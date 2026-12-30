//! Prefix-code route over recent pages and permanent cohorts on real decisions.
#[path = "prefix_route/access.rs"]
mod access;
#[path = "shoal/codec.rs"]
mod base;
#[path = "prefix_route/checks.rs"]
mod checks;
#[path = "prefix_route/codec.rs"]
mod codec;
#[path = "prefix_route/compare.rs"]
mod compare;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "prefix_route/files.rs"]
mod files;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "prefix_route/install.rs"]
mod install;
#[path = "run_labels/map.rs"]
mod map;
#[path = "prefix_route/root.rs"]
mod root;
#[path = "prefix_route/route.rs"]
mod route;

use codec::{FRONT, Id, PermPage, RECENT_SLOTS};
use files::{Plan, Trial};
use qoredb_goals::canonical::sha256_hex;
use root::{Gate, Meter, Root, admit_positions, digest, page_path};
use route::{REGIONS, RegionRoute, Target, region_of};
use serde_json::{Value, json};
use std::fs;

const PLAN: &[u8] = include_bytes!("../../../docs/research/prefix-route-protocol.md");

fn err<T>(result: root::Result<T>, want: &str) {
    assert_eq!(result.err(), Some(want));
}

fn route_bytes(root: &Root, id: u8) -> Vec<u8> {
    root.route(id).unwrap().encode().unwrap()
}

fn merge(report: &mut Value, rest: Value) {
    let map = report.as_object_mut().unwrap();
    for (key, value) in rest.as_object().unwrap() {
        map.insert(key.clone(), value.clone());
    }
}

#[test]
fn prefix_route_file_trial() {
    let mut h = history::build();
    let fixture = data::build(&mut h);
    let ordered = fixture.rows;
    assert_eq!(ordered.len(), 107);
    let region0: Vec<Id> = ordered
        .iter()
        .filter(|c| region_of(&c.name) == 0)
        .map(|c| c.name)
        .collect();
    assert!(region0.len() >= 64, "region zero names {}", region0.len());
    let batch1 = region0[..32].to_vec();
    let batch2 = ordered[64..96].iter().map(|c| c.name).collect::<Vec<_>>();
    assert!(
        batch2
            .iter()
            .all(|n| region_of(n) == 0 && !batch1.contains(n))
    );

    let tmp = tempfile::tempdir().unwrap();
    let cold = tmp.path().join("cold");
    fs::create_dir_all(cold.join("pages")).unwrap();
    let [a, b] = ["a", "b"].map(|name| tmp.path().join(name));
    for home in [&a, &b] {
        fs::create_dir(home).unwrap();
    }
    fs::write(cold.join("capsules.bin"), []).unwrap();
    fs::write(cold.join("next"), 0u32.to_le_bytes()).unwrap();
    let initial = Root {
        ids: [h.main.store_id.0, h.side.branch_id.0],
        through: 0,
        capsule_len: 0,
        front: Vec::new(),
        recent: Vec::new(),
        perm: Vec::new(),
        regions: Vec::new(),
        empty: (1 << REGIONS) - 1,
        seals: Vec::new(),
    };
    let initial_bytes = initial.encode().len();
    let mut gate = Gate::selected(&initial);
    let mut meter = Meter::default();
    let mut oracle = Meter::default();
    let homes = [a.as_path(), b.as_path()];
    gate.publish(&initial, &initial, &homes, &mut meter)
        .unwrap();
    let mut trial = Trial {
        cold: &cold,
        homes: [a.clone(), b.clone()],
        gate,
        root: initial,
        meter,
    };

    for cap in ordered.iter().take(FRONT) {
        trial.append(*cap).unwrap();
    }
    err(trial.append(ordered[FRONT]), "front full");
    let coverage = trial.root.coverage().unwrap();
    assert_eq!(coverage, FRONT as u64);
    assert_eq!(admit_positions(coverage, coverage, 8), Ok(8));
    assert_eq!(admit_positions(coverage - 1, coverage, 8), Err("ninth"));
    checks::front_guard(&mut trial);
    let mut live_checks = checks::replay(&trial, &ordered[..FRONT], &mut oracle);
    let mut index = FRONT;
    while index < ordered.len() {
        let end = match index {
            24 => 30,
            30 => 32,
            _ => (index + FRONT).min(ordered.len()),
        };
        for cap in &ordered[index..end] {
            if cap.position == 52 {
                checks::read_only(&mut trial, *cap);
            } else {
                trial.append(*cap).unwrap();
            }
        }
        if index == 30 {
            err(trial.append(ordered[end]), "front full");
        }
        trial.flush().unwrap();
        live_checks += checks::replay(&trial, &ordered[..end], &mut oracle);
        index = end;
    }
    assert!(trial.root.front.is_empty());
    assert_eq!(trial.root.through, 107);
    assert_eq!(trial.root.recent.len(), 4);
    let flushed_region0 = route_bytes(&trial.root, 0);
    let flushed_region1 = route_bytes(&trial.root, 1);
    let before_home = trial.open(&a).unwrap();
    let old_pending = before_home
        .resolve(&trial.gate, &cold, &ordered[0].name, &mut trial.meter)
        .unwrap();

    checks::partial_settle(&mut trial, &batch1);
    let plan1 = trial.stage_settle(&batch1).unwrap();
    let plan2 = trial.stage_settle(&batch2).unwrap();
    fs::write(a.join("stage"), b"occupied").unwrap();
    err(trial.publish(plan1.clone()), "stage exists");
    fs::remove_file(a.join("stage")).unwrap();
    checks::staged_both(&mut trial, &plan1);
    trial.publish(plan1).unwrap();
    live_checks += checks::replay(&trial, &ordered, &mut oracle);
    err(trial.publish(plan2.clone()), "old-owner");
    trial.abandon(&plan2).unwrap();
    assert!(trial.meter.abandoned_pages >= 2);
    assert_eq!(route_bytes(&trial.root, 1), flushed_region1);
    err(
        before_home.finish(&trial.gate, old_pending, None),
        "stale-root",
    );
    let bad_root = checks::forged_misroute(&trial);
    let bad_plan = Plan {
        before: trial.root.clone(),
        after: bad_root,
        policy: trial.gate.policy(),
        written: Vec::new(),
    };
    err(trial.publish(bad_plan), "omitted old member");

    let mut omitted = trial.stage_settle(&batch2).unwrap();
    let (page_id, _) = omitted.written[0];
    let path = page_path(&cold, page_id);
    let raw: [u8; 512] = fs::read(&path).unwrap().try_into().unwrap();
    let mut page = PermPage::decode(&raw).unwrap();
    page.entries.pop().unwrap();
    let resealed = page.encode();
    fs::write(&path, resealed).unwrap();
    let new_digest = digest(&resealed);
    omitted.written[0].1 = new_digest;
    omitted
        .after
        .perm
        .iter_mut()
        .find(|d| d.page == page_id)
        .unwrap()
        .digest = new_digest;
    err(trial.publish(omitted.clone()), "omitted old member");
    trial.abandon(&omitted).unwrap();
    checks::withdraw(&mut trial, &batch2);
    live_checks += checks::replay(&trial, &ordered, &mut oracle);
    assert_eq!(trial.root.perm.len(), 4);
    assert_eq!(trial.root.recent.len(), 3);
    assert_eq!(route_bytes(&trial.root, 1), flushed_region1);
    assert_ne!(route_bytes(&trial.root, 0), flushed_region0);
    assert!(trial.root.route(0).unwrap().leaves().len() >= 3);

    let service = trial.meter;
    install::validate_files(&trial.root, &cold, &ordered, &mut oracle).unwrap();

    let home = trial.open(&b).unwrap();
    let absent = codec::map_name("nb/0001", false).unwrap();
    let mut absent_root = trial.root.clone();
    absent_root.regions.retain(|r| r.id != region_of(&absent));
    err(Root::decode(&absent_root.encode()), "missing-route");
    err(
        access::lookup(&absent_root, &cold, &absent, &mut Meter::default()),
        "missing-route",
    );
    let pending = home
        .resolve(&trial.gate, &cold, &absent, &mut trial.meter)
        .unwrap();
    trial.gate.permit(false).unwrap();
    err(home.finish(&trial.gate, pending, None), "denied");
    trial.gate.permit(true).unwrap();
    let pending = home
        .resolve(&trial.gate, &cold, &absent, &mut trial.meter)
        .unwrap();
    trial.gate.permit(false).unwrap();
    trial.gate.permit(true).unwrap();
    err(home.finish(&trial.gate, pending, None), "stale");
    let fresh = home
        .resolve(&trial.gate, &cold, &absent, &mut trial.meter)
        .unwrap();
    assert!(home.finish(&trial.gate, fresh, None).unwrap().is_none());

    let cap_path = cold.join("capsules.bin");
    let original_caps = fs::read(&cap_path).unwrap();
    let pending = home
        .resolve(&trial.gate, &cold, &ordered[0].name, &mut trial.meter)
        .unwrap();
    fs::rename(&cap_path, cold.join("cut-away")).unwrap();
    err(home.finish(&trial.gate, pending, None), "lost-bytes");
    fs::rename(cold.join("cut-away"), &cap_path).unwrap();
    let mut bad_caps = original_caps.clone();
    bad_caps[20] ^= 1;
    fs::write(&cap_path, &bad_caps).unwrap();
    err(
        home.resolve(&trial.gate, &cold, &ordered[0].name, &mut trial.meter),
        "corrupt-caps",
    );
    fs::write(&cap_path, &original_caps).unwrap();

    let last_recent = (trial.root.recent.last().unwrap().base / RECENT_SLOTS as u64) as u16;
    let last_name = ordered
        .iter()
        .find(|c| {
            let route = trial.root.route(region_of(&c.name)).unwrap();
            let map = route.map().unwrap();
            matches!(
                route.trail(&map, &c.name).unwrap().0,
                Target::Recent { page } if page == last_recent
            )
        })
        .unwrap()
        .name;
    let desc = trial.root.recent_page(last_recent).unwrap();
    let lost_path = page_path(&cold, desc.page);
    let original_page = fs::read(&lost_path).unwrap();
    fs::remove_file(&lost_path).unwrap();
    err(
        home.resolve(&trial.gate, &cold, &last_name, &mut trial.meter),
        "miss-page",
    );
    fs::write(&lost_path, &original_page).unwrap();
    let mut tampered = original_page.clone();
    tampered[100] ^= 1;
    fs::write(&lost_path, &tampered).unwrap();
    err(
        home.resolve(&trial.gate, &cold, &last_name, &mut trial.meter),
        "bad-seal",
    );
    fs::write(&lost_path, &original_page).unwrap();
    let fault_meter = trial.meter;

    let root_bytes = fs::read(trial.gate.path(&a, true)).unwrap();
    assert_eq!(root_bytes, fs::read(trial.gate.path(&b, true)).unwrap());
    let reopened_root = Root::decode(&root_bytes).unwrap();
    let mut reopened = Trial {
        cold: &cold,
        homes: [a.clone(), b.clone()],
        gate: trial.gate.clone(),
        root: reopened_root,
        meter: Meter::default(),
    };
    let cold_home = reopened.open(&a).unwrap();
    assert_eq!(reopened.meter.startup_read, root_bytes.len() as u64);
    let before = (
        reopened.meter.page_read_sectors,
        reopened.meter.capsule_read_sectors,
    );
    for cap in &ordered {
        let p = cold_home
            .resolve(&reopened.gate, &cold, &cap.name, &mut reopened.meter)
            .unwrap();
        let got = cold_home
            .finish(&reopened.gate, p, Some(&cap.intent_hex()))
            .unwrap()
            .unwrap();
        assert_eq!(got, (cap.position, *cap));
    }
    let hit_pages = reopened.meter.page_read_sectors - before.0;
    let hit_capsules = reopened.meter.capsule_read_sectors - before.1;
    assert_eq!(hit_pages, ordered.len() as u64);
    let before = (
        reopened.meter.page_read_sectors,
        reopened.meter.capsule_read_sectors,
    );
    let mut misses = 0;
    for n in 0..38 {
        let id = format!("nb/{n:04}");
        for side in [false, true] {
            let name = codec::map_name(&id, side).unwrap();
            let p = cold_home
                .resolve(&reopened.gate, &cold, &name, &mut reopened.meter)
                .unwrap();
            assert!(cold_home.finish(&reopened.gate, p, None).unwrap().is_none());
            misses += 1;
        }
    }
    let miss_pages = reopened.meter.page_read_sectors - before.0;
    let miss_capsules = reopened.meter.capsule_read_sectors - before.1;
    assert_eq!((misses, miss_pages, miss_capsules), (76, 76, 0));
    let mut changed_refused = 0;
    for cap in &ordered {
        let mut changed = *cap;
        changed.intent[0] ^= 1;
        let p = cold_home
            .resolve(&reopened.gate, &cold, &cap.name, &mut reopened.meter)
            .unwrap();
        err(
            cold_home.finish(&reopened.gate, p, Some(&changed.intent_hex())),
            "intent",
        );
        changed_refused += 1;
    }
    let writes = (
        reopened.meter.capsule_write,
        reopened.meter.page_write_sectors,
        reopened.meter.home_write,
    );
    reopened.append(ordered[0]).unwrap();
    let mut changed = ordered[0];
    changed.intent[31] ^= 1;
    err(reopened.append(changed), "intent");
    assert_eq!(
        writes,
        (
            reopened.meter.capsule_write,
            reopened.meter.page_write_sectors,
            reopened.meter.home_write
        )
    );
    install::validate_files(&reopened.root, &cold, &ordered, &mut oracle).unwrap();
    let comparison = compare::report(&ordered).unwrap();
    assert_eq!(
        comparison["skewed"]["shorter_code_on_population"],
        json!(true)
    );
    assert_eq!(
        comparison["balanced"]["shorter_code_on_population"],
        json!(false)
    );

    let root = &reopened.root;
    let map_bytes: usize = root.regions.iter().map(|r| r.bits.len()).sum();
    let route_bytes: usize = root.regions.iter().map(|r| r.encode().unwrap().len()).sum();
    let tree_bytes = route_bytes - map_bytes - 5 * root.regions.len();
    let pilot_bytes: usize = root
        .regions
        .iter()
        .flat_map(RegionRoute::leaves)
        .map(|t| match t {
            Target::Perm { pilot, .. } => pilot.len(),
            Target::Recent { .. } => 0,
        })
        .sum();
    let mut report = json!({
        "schema": "qoredb-reference/prefix-route/v1",
        "protocol_sha256": sha256_hex(PLAN),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "payload": fixture.payload_bytes,
        "capsules": ordered.len(),
        "nonwrites": fixture.nonwrites,
        "shared_main_side_ids": fixture.shared_ids,
        "exact_retries": fixture.exact_retries,
        "changed_intents_refused": fixture.changed_refused,
        "regions": REGIONS,
        "front_capacity": FRONT,
        "recent_slots": RECENT_SLOTS,
    });
    merge(
        &mut report,
        json!({
            "recent_pages": root.recent.len(),
            "permanent_pages": root.perm.len(),
            "settled_batches": 2,
            "settled_members": 64,
            "cold_hits": ordered.len(),
            "hit_page_sectors": hit_pages,
            "hit_capsule_sectors": hit_capsules,
            "live_cut_rechecks":live_checks,
            "fresh_misses": misses,
            "miss_page_sectors": miss_pages,
            "miss_capsule_sectors": miss_capsules,
            "changed_bindings_refused": changed_refused,
            "initial_root_bytes": initial_bytes,
            "root_bytes": root.encode().len(),
            "route_bytes": route_bytes,
            "map_bytes": map_bytes,
            "tree_bytes": tree_bytes,
            "pilot_bytes": pilot_bytes,
        }),
    );
    merge(
        &mut report,
        json!({
            "page_seals_bytes": (root.recent.len() + root.perm.len()) * 32,
            "capsule_seals_bytes": root.seals.len() * 32,
            "capsule_bytes": root.capsule_len,
            "route_leaves": root.regions.iter().map(|r| r.leaves().len()).collect::<Vec<_>>(),
            "route_bytes_by_region": root.regions.iter().map(|r| r.encode().unwrap().len()).collect::<Vec<_>>(),
            "comparison": comparison,
            "limits": {
                "region_members_refusal": route::MAX_REGION_MEMBERS,
                "max_leaves": route::MAX_LEAVES,
                "static_map_cells": 1u64 << 24,
                "linear_root_serialization": true,
                "linear_region_rebuild": true,
                "static_compiler_not_renewal": true
            },
            "work": service,
            "fault_work": fault_meter,
            "oracle": oracle,
            "cold_work": reopened.meter,
        }),
    );
    merge(
        &mut report,
        json!({
            "forged_misroute_refused": true,
            "resealed_omission_refused": true,
            "changed_capsule_refused": true,
            "lost_page_refused": true,
            "tampered_page_refused": true,
            "revoked_inflight_refused": true,
            "stale_reader_refused": true,
            "stale_owner_refused": true,
            "unselected_pages_abandoned": true,
            "front_full_refused": true,
            "ninth_position_refused": true,
            "unchanged_region_bytes": true,
            "retry_no_write": true,
            "missing_route_not_absence": true,
            "read_only_invalidates_miss":true,
            "lost_front_reply_replayed":true,
            "interrupted_between_homes":true,
            "both_renamed_before_selection":true,
            "partial_settlement_cleaned":true,
            "front_capsule_loss_refused":true,
            "partial_page_room_reserved":true,
            "old_page_withdrawn":true,
            "lost_capsule_guard_refused":true,
        }),
    );
    println!(
        "\nQOREDB_PREFIX_ROUTE {}",
        serde_json::to_string(&report).unwrap()
    );
}
