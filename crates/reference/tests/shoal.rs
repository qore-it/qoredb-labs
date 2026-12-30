//! Actual sharded unordered membership pages with checked local labels.
#[path = "shoal/codec.rs"]
mod codec;
#[path = "shoal/fixture.rs"]
mod data;
#[path = "shoal/files.rs"]
mod files;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "shoal/install.rs"]
mod install;
#[path = "run_labels/map.rs"]
mod map;
#[path = "shoal/negative.rs"]
mod negative;
#[path = "shoal/root.rs"]
mod root;
#[path = "shoal/trial.rs"]
mod trial;

use codec::{Capsule, FRONT, HOT, PAGE, SHARDS};
use qoredb_goals::canonical::sha256_hex;
use root::{Gate, Meter, admit_positions, err, page_path};
use serde_json::json;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use trial::Trial;

const PLAN: &[u8] = include_bytes!("../../../docs/research/shoal-protocol.md");
const COLD: usize = 51;

fn id_side(capsule: &Capsule) -> (&str, bool) {
    (
        std::str::from_utf8(&capsule.name[9..16]).unwrap(),
        capsule.scope == 2,
    )
}

fn allocated_page_bytes(cold: &Path) -> u64 {
    (0..SHARDS)
        .flat_map(|si| fs::read_dir(cold.join(format!("s{si}"))).unwrap())
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.file_name() != "next")
        .map(|entry| entry.metadata().unwrap().len())
        .sum()
}

fn merge(report: &mut serde_json::Value, rest: serde_json::Value) {
    let map = report.as_object_mut().unwrap();
    for (key, value) in rest.as_object().unwrap() {
        map.insert(key.clone(), value.clone());
    }
}

#[test]
fn shoal_file_trial() {
    let mut h = history::build();
    let fixture = data::build(&mut h);
    let ordered = fixture.rows;
    let tmp = tempfile::tempdir().unwrap();
    let cold = tmp.path();
    let [a, b] = ["a", "b"].map(|name| {
        let path = cold.join(name);
        fs::create_dir(&path).unwrap();
        path
    });
    let homes = [a.as_path(), b.as_path()];
    for si in 0..SHARDS {
        fs::create_dir(cold.join(format!("s{si}"))).unwrap();
        fs::write(cold.join(format!("s{si}/next")), 0u32.to_le_bytes()).unwrap();
    }
    fs::File::create(cold.join("capsules.bin")).unwrap();
    let root = root::Root {
        ids: [h.main.store_id.0, h.side.branch_id.0],
        through: 0,
        capsule_len: 0,
        shards: vec![
            root::ShardDesc {
                pages: Vec::new(),
                map: Vec::new(),
            };
            SHARDS
        ],
        front: Vec::new(),
        seals: Vec::new(),
    };
    let initial_root_bytes = root.encode().len();
    let mut gate = Gate::selected(&root);
    let mut meter = Meter::default();
    gate.publish(&root, &root, &homes, &mut meter).unwrap();
    let mut trial = Trial {
        cold,
        homes,
        gate,
        root,
        meter,
    };
    for cap in ordered.iter().take(COLD) {
        trial.append(*cap).unwrap();
        if trial.root.front.len() == FRONT {
            trial.flush().unwrap();
        }
    }
    trial.flush().unwrap();

    let home = trial.open(&a).unwrap();
    assert_eq!(home.coverage().unwrap(), COLD as u64);
    assert_eq!(
        trial
            .hit(&home, true, "rq/0036", None)
            .unwrap()
            .unwrap()
            .1
            .scope,
        2
    );
    let miss = home
        .resolve(&trial.gate, false, "rq/0036", &mut trial.meter)
        .unwrap();
    let hit = home
        .resolve(&trial.gate, true, "rq/0036", &mut trial.meter)
        .unwrap();
    let cap52 = ordered[COLD];
    trial.append(cap52).unwrap();
    err(home.finish(&trial.gate, miss, None), "stale");
    err(home.finish(&trial.gate, hit, None), "stale");
    err(
        home.resolve(&trial.gate, false, "rq/0036", &mut trial.meter),
        "stale-root",
    );

    let opener = trial.open(&b).unwrap();
    let before = (
        trial.meter.page_read_sectors,
        trial.meter.capsule_read_sectors,
    );
    assert_eq!(
        trial
            .hit(&opener, false, "rq/0036", Some(&cap52.intent_hex()))
            .unwrap()
            .unwrap(),
        (cap52.position, cap52)
    );
    let front_hit_page_reads = trial.meter.page_read_sectors - before.0;
    let front_hit_capsule_reads = trial.meter.capsule_read_sectors - before.1;
    assert_eq!((front_hit_page_reads, front_hit_capsule_reads), (0, 0));
    let wrong = opener
        .resolve(&trial.gate, false, "rq/0036", &mut trial.meter)
        .unwrap();
    err(opener.finish(&trial.gate, wrong, Some("00")), "intent");

    trial.flush().unwrap();
    assert!(trial.root.front.is_empty());
    let flushed = trial.open(&a).unwrap();
    let before = (
        trial.meter.page_read_sectors,
        trial.meter.capsule_read_sectors,
    );
    assert_eq!(
        trial
            .hit(&flushed, false, "rq/0036", Some(&cap52.intent_hex()))
            .unwrap()
            .unwrap(),
        (cap52.position, cap52)
    );
    assert!(
        trial.meter.page_read_sectors > before.0 && trial.meter.capsule_read_sectors > before.1
    );

    let snapshot_shards = trial.root.shards.clone();
    let snapshot_pages: BTreeMap<(usize, u32), Vec<u8>> = trial
        .root
        .shards
        .iter()
        .enumerate()
        .flat_map(|(si, s)| {
            s.pages
                .iter()
                .map(move |d| ((si, d.page), fs::read(page_path(cold, si, d.page)).unwrap()))
        })
        .collect();

    let mut index = COLD + 1;
    trial.gate.permit(false).unwrap();
    err(trial.append(ordered[index]), "denied");
    trial.gate.permit(true).unwrap();
    // Interrupt after writing the new capsule, before selecting its root.
    let blocked = a.join("stage");
    fs::write(&blocked, b"occupied").unwrap();
    err(trial.append(ordered[index]), "stage exists");
    let prior = trial.open_site(0).unwrap();
    let (id, side) = id_side(&ordered[index]);
    assert!(trial.hit(&prior, side, id, None).unwrap().is_none());
    fs::remove_file(blocked).unwrap();
    trial.append(ordered[index]).unwrap();
    let retry_after_failure = true;
    let writes = (trial.meter.capsule_write, trial.meter.page_write_sectors);
    trial.append(ordered[index]).unwrap();
    let lost_ack_no_write = writes == (trial.meter.capsule_write, trial.meter.page_write_sectors);
    assert!(lost_ack_no_write);
    index += 1;
    while trial.root.front.len() < FRONT {
        trial.append(ordered[index]).unwrap();
        index += 1;
    }
    let writes = trial.meter.capsule_write;
    err(trial.append(ordered[index]), "front full");
    let front_full_refused = writes == trial.meter.capsule_write;
    assert!(front_full_refused);
    let coverage = trial.root.coverage().unwrap();
    assert_eq!(admit_positions(coverage, coverage, 8), Ok(8));
    assert_eq!(admit_positions(coverage - 1, coverage, 8), Err("ninth"));

    let staged = trial.stage().unwrap().unwrap();
    let held = trial.open(&b).unwrap();
    let (id, side) = id_side(&ordered[index - 1]);
    let pending = held
        .resolve(&trial.gate, side, id, &mut trial.meter)
        .unwrap();
    assert!(held.finish(&trial.gate, pending, None).unwrap().is_some());
    trial.abandon(&staged).unwrap();
    let staged_abandoned = trial.meter.abandoned_pages > 0;
    trial.flush().unwrap();

    while trial.root.front.len() < 3 {
        trial.append(ordered[index]).unwrap();
        index += 1;
    }
    let old_plan = trial.stage().unwrap().unwrap();
    trial.append(ordered[index]).unwrap();
    index += 1;
    err(trial.publish(&old_plan), "old-owner");
    trial.abandon(&old_plan).unwrap();
    let old_owner_refused = true;
    trial.flush().unwrap();

    let mut preserved: Option<(u32, [u8; 32], Vec<u8>)> = None;
    let mut split_before: Option<root::Root> = None;
    let mut split_events = 0;
    let mut forged_plans = 0;
    while index < ordered.len() {
        let before_pages = trial.root.shards[HOT].pages.len();
        let batch = (index + FRONT).min(ordered.len());
        while index < batch {
            trial.append(ordered[index]).unwrap();
            index += 1;
        }
        let plan = trial.stage().unwrap().unwrap();
        if before_pages >= 2 && split_events == 1 {
            negative::bad_flush(&mut trial, &plan);
            forged_plans += 1;
        }
        trial.publish(&plan).unwrap();
        err(trial.abandon(&plan), "live page");
        let pages = trial.root.shards[HOT].pages.len();
        if pages > before_pages {
            split_events += 1;
        }
        if pages >= 2 && preserved.is_none() {
            let desc = trial.root.shards[HOT].pages[0].clone();
            preserved = Some((
                desc.page,
                desc.digest,
                fs::read(page_path(cold, HOT, desc.page)).unwrap(),
            ));
            split_before = Some(trial.root.clone());
        }
    }
    assert!(split_events >= 2 && preserved.is_some() && forged_plans > 0);
    let snapshot_hot_pages = preserved.unwrap();
    assert_eq!(
        trial.root.shards[HOT].pages[0],
        root::PageDesc {
            page: snapshot_hot_pages.0,
            digest: snapshot_hot_pages.1,
        }
    );
    assert_eq!(
        fs::read(page_path(cold, HOT, snapshot_hot_pages.0)).unwrap(),
        snapshot_hot_pages.2
    );
    for si in 1..SHARDS {
        assert_eq!(trial.root.shards[si], snapshot_shards[si]);
        for desc in &trial.root.shards[si].pages {
            assert_eq!(
                fs::read(page_path(cold, si, desc.page)).unwrap(),
                snapshot_pages[&(si, desc.page)]
            );
        }
    }
    let live_pages: u64 = trial.root.shards.iter().map(|s| s.pages.len() as u64).sum();
    let page_writes_before_faults = trial.meter.page_write_sectors;
    assert_eq!(trial.root.coverage().unwrap(), ordered.len() as u64);
    assert!(trial.root.front.is_empty());

    let before = trial.meter.startup_read;
    let final_home = trial.open(&b).unwrap();
    let cold_open_reads = trial.meter.startup_read - before;
    assert_eq!(cold_open_reads, trial.root.encode().len() as u64);
    let before = (
        trial.meter.page_read_sectors,
        trial.meter.capsule_read_sectors,
    );
    for capsule in &ordered {
        let (id, side) = id_side(capsule);
        let got = trial
            .hit(&final_home, side, id, Some(&capsule.intent_hex()))
            .unwrap()
            .unwrap();
        assert_eq!(got, (capsule.position, *capsule));
    }
    let hit_page_sectors = trial.meter.page_read_sectors - before.0;
    let hit_capsule_sectors = trial.meter.capsule_read_sectors - before.1;
    assert_eq!(hit_page_sectors, ordered.len() as u64);
    let mut mismatches = 0;
    for c in &ordered {
        let mut changed = *c;
        changed.intent[0] ^= 1;
        let (id, side) = id_side(c);
        err(
            trial.hit(&final_home, side, id, Some(&changed.intent_hex())),
            "intent",
        );
        mismatches += 1;
    }
    // A last reply may have been lost long before the current front.
    let before_writes = (trial.meter.home_write, trial.meter.capsule_write);
    trial.append(ordered[0]).unwrap();
    let mut changed = ordered[0];
    changed.intent[31] ^= 1;
    err(trial.append(changed), "intent");
    assert_eq!(
        before_writes,
        (trial.meter.home_write, trial.meter.capsule_write)
    );

    let before = (
        trial.meter.page_read_sectors,
        trial.meter.capsule_read_sectors,
    );
    for n in 0..38 {
        let id = format!("nb/{n:04}");
        for side in [false, true] {
            let pending = final_home
                .resolve(&trial.gate, side, &id, &mut trial.meter)
                .unwrap();
            assert!(
                final_home
                    .finish(&trial.gate, pending, None)
                    .unwrap()
                    .is_none()
            );
        }
    }
    let miss_page_sectors = trial.meter.page_read_sectors - before.0;
    let miss_capsule_sectors = trial.meter.capsule_read_sectors - before.1;
    assert_eq!((miss_page_sectors, miss_capsule_sectors), (76, 0));

    let service = trial.meter;
    assert_eq!(
        service.page_write_sectors,
        live_pages + service.retired_pages + service.abandoned_pages
    );
    let mut oracle = root::Meter::default();
    install::validate_files(&trial.root, cold, &ordered, &mut oracle).unwrap();
    trial.meter = root::Meter::default();
    let negatives = negative::run(&mut trial, split_before.as_ref().unwrap(), &ordered).unwrap();
    fs::remove_file(a.join("current")).unwrap();
    err(trial.open(&a), "miss-home");
    let survivor = trial.open(&b).unwrap();
    let (id, side) = id_side(&ordered[0]);
    assert_eq!(
        trial.hit(&survivor, side, id, None).unwrap(),
        Some((1, ordered[0]))
    );
    let hot_pages = trial.root.shards[HOT].pages.len();
    let map_bytes: u64 = trial.root.shards.iter().map(|s| s.map.len() as u64).sum();
    let allocated_bytes = allocated_page_bytes(cold);
    assert_eq!(allocated_bytes, live_pages * PAGE as u64);
    let mut report = json!({
        "schema": "qoredb-reference/shoal/v1",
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
        "front_capacity": FRONT,
        "shards": SHARDS,
        "hot_shard": HOT,
        "hot_pages": hot_pages,
        "split_events": split_events,
        "live_pages": live_pages,
        "cold_open_reads": cold_open_reads,
        "initial_root_bytes": initial_root_bytes,
        "root_bytes": trial.root.encode().len(),
        "map_bytes": map_bytes,
        "capsule_seals_bytes": trial.root.seals.len() as u64 * 32,
        "capsule_file_bytes": trial.root.capsule_len,
        "live_page_bytes": live_pages * PAGE as u64,
        "allocated_page_bytes": allocated_bytes,
        "fault_refusals": negatives.fault_refusals,
    });
    merge(
        &mut report,
        json!({
            "retry_after_failed_publication": retry_after_failure,
            "lost_ack_no_write": lost_ack_no_write,
            "front_full_refused": front_full_refused,
            "changed_bindings_refused":mismatches,
            "staged_tamper_rounds":forged_plans,
            "earliest_retry_after_home_loss":true,
            "staged_interruption_abandoned": staged_abandoned,
            "old_owner_refused": old_owner_refused,
            "front_hit_page_reads": front_hit_page_reads,
            "front_hit_capsule_reads": front_hit_capsule_reads,
            "hit_page_sectors": hit_page_sectors,
            "hit_capsule_sectors": hit_capsule_sectors,
            "miss_page_sectors": miss_page_sectors,
            "miss_capsule_sectors": miss_capsule_sectors,
            "page_writes_before_faults": page_writes_before_faults,
            "work": service,
            "oracle": oracle,
            "fault_work": trial.meter,
        }),
    );
    println!("\nQOREDB_SHOAL {}", serde_json::to_string(&report).unwrap());
}
