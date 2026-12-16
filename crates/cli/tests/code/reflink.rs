use crate::{extent_support::*, harness::*, support::*, wire::Client};
use serde_json::{Value, json};
use std::{fs, time::Duration};

const FLAG: &str = "--reflink-repair";

fn empty() -> Value {
    json!({"cloned_files":0,"cloned_bytes":0,"patched_pieces":0,"patched_bytes":0,
        "fallback_files":0,"fallback_bytes":0})
}

fn repair(work: &Value, files: u64, bytes: u64) {
    let stats = &work["reflink"];
    let n = |field: &str| count(&stats[field], field);
    let charged = |field: &str| {
        work["members"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| count(&m[field], field))
            .sum::<u64>()
    };
    assert_eq!(stats.as_object().unwrap().len(), 6);
    assert_eq!(n("cloned_files") + n("fallback_files"), files);
    assert_eq!(n("cloned_bytes") + n("fallback_bytes"), bytes);
    assert_eq!(n("patched_pieces"), n("cloned_files"));
    assert_eq!(
        charged("written_bytes"),
        n("patched_bytes") + n("fallback_bytes")
    );
    assert_eq!(charged("repaired"), files);
    assert_eq!(charged("damaged"), files);
    assert_eq!(charged("readback_bytes"), bytes);
    assert!(n("cloned_files") == 0 || (1..n("cloned_bytes")).contains(&n("patched_bytes")));
}

#[test]
fn reflink_refuses_malformed_or_incompatible_bindings() {
    let temp = workspace();
    let root = temp.path().join("missing");
    let code = code_root(&temp, "target");
    for flags in [
        &[FLAG, FLAG][..],
        &["--reflink-repair=true"],
        &[FLAG, "--source-dir", "x"],
    ] {
        let output = code_run("repair-code", &root, &code, flags);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
    let sock = temp.path().join("incorrect.sock");
    let out = code_run("serve", &root, &code, &["--socket", path_of(&sock), FLAG]);
    assert_eq!(out.status.code(), Some(2));
    assert!(!sock.exists() && !root.exists());
    let seeded = seed_code(&temp, 8);
    let before = shard_files(&seeded.code);
    let failed = code_run("repair-code", &seeded.root, &seeded.code, &[FLAG]);
    assert_eq!(failed.status.code(), Some(1), "{failed:?}");
    let mut spec = ServeSpec::new(&seeded.root, &sock).tier_code(&seeded.code, None, true);
    spec.extra
        .extend(["--code-scrub-ms".into(), "10".into(), FLAG.into()]);
    let refused = Server::start_expect_exit(&spec, Duration::from_secs(15));
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stderr.contains("grouped coded extents"));
    assert!(!sock.exists());
    assert_eq!(shard_files(&seeded.code), before);
}

#[test]
fn reflink_parallel_repair_keeps_recovery_and_return_charges_separate() {
    let temp = workspace();
    let s = seed_grouped_as(&temp, 32, 8, Some("cycle"));
    let before = describe(&s.code);
    let break_slot = |slot: usize| {
        let files = slot_shards(&s.code, slot);
        assert_eq!(files.len(), 2);
        let mut bytes = 0;
        for file in files {
            let mut data = fs::read(&file).unwrap();
            bytes += data.len() as u64;
            data[0] ^= 1;
            fs::write(&file, data).unwrap();
        }
        bytes
    };
    let bytes = break_slot(0);
    let offline = code_cli(
        "repair-code",
        &s.root,
        &s.code,
        &[FLAG, "--group", "0", "--withhold", "2"],
    );
    repair(&offline, 2, bytes);
    assert_eq!(describe(&s.code), before);
    let conventional = code_cli("repair-code", &s.root, &s.code, &[]);
    assert!(conventional.get("reflink").is_none());

    let recovering = break_slot(4);
    let returning = break_slot(6);
    let hidden = [6, 7].map(|i| remove_slot_dir(&s.code, i));
    let sock = temp.path().join("repair.sock");
    let mut spec = ServeSpec::new(&s.root, &sock).tier_code(&s.code, None, true);
    spec.extra.extend(
        [
            FLAG,
            "--code-scrub-ms",
            "5",
            "--code-scrub-batch",
            "2",
            "--code-scrub-lanes",
            "2",
        ]
        .map(std::ffi::OsString::from),
    );
    let mut server = Server::start(&spec);
    assert_eq!(server.ready["reflink_repair"], true);
    let mut client = Client::connect(&sock).unwrap();
    let waiting = wait(&mut client, json!({"op":"code_scrub"}), |r| {
        r["phase"] == "waiting"
    });
    assert_eq!(waiting["verified_ranges"], 0);
    repair(&waiting["work"], 2, recovering);
    assert_eq!(waiting["return_work"]["reflink"], empty());
    for (index, dir) in hidden.iter().enumerate() {
        restore_slot_dir(&s.code, dir, 6 + index);
    }
    assert_eq!(client.ok(json!({"op":"code_scrub_return","group":3})), true);
    let done = wait(&mut client, json!({"op":"code_scrub"}), |r| {
        r["phase"] == "complete"
    });
    assert_eq!(done["work"], waiting["work"]);
    repair(&done["return_work"], 2, returning);
    assert_eq!(done["verified_ranges"], s.ranges);
    assert_server_points(&mut client, s.transactions);
    stop_server(&mut server, &mut client);
    assert_eq!(describe(&s.code), before);

    let mut server = Server::start(&ServeSpec::new(&s.root, &sock).tier_code(&s.code, None, true));
    assert!(server.ready.get("reflink_repair").is_none());
    let mut client = Client::connect(&sock).unwrap();
    let reset = client.ok(json!({"op":"code_scrub"}));
    assert!(reset["work"].get("reflink").is_none());
    assert_eq!(reset["verified_ranges"], 0);
    assert_server_points(&mut client, s.transactions);
    stop_server(&mut server, &mut client);
}
