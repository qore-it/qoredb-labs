use super::*;
use crate::order_check::history::waves::expected;
use crate::order_check::ledger::{ballots, charge, put};
use crate::order_check::waves::storage::{certificates, ledger, state};
use order::wave::{Case, Copy as Image, Mark, Step, Totals};
use qoredb_goals::canonical::sha256_hex;

const DOMAIN: [u8; 16] = [9; 16];

fn config(domain: [u8; 16]) -> Value {
    json!({"domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]})
}

fn owners() -> Value {
    json!([
        [
            10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10
        ],
        [
            11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11
        ]
    ])
}

fn step(h: &Expected, g: usize) -> Step {
    let run = &h.runs[g];
    Step {
        inputs_ns: 1,
        launched_ns: 1,
        release_ns: 1,
        ack_ns: 2,
        read_ns: 3,
        flushed_ns: 3,
        end_ns: 4,
        tip: run.tip["digest"].as_str().unwrap().to_owned(),
        decisions: run.plan["outcomes"].clone(),
        delivered: h.delivered[g].clone(),
        members: std::array::from_fn(|i| Mark {
            member: i as u8,
            ledger_sequence: 4,
            vote_bytes: 0,
            installed: 0,
            pending: 0,
            proof_through: 0,
            carried: 0,
            folds: 0,
            seals: 0,
            open_handles: 0,
            retired: 0,
            retire_ns: 0,
        }),
    }
}

fn sample(
    h: &Expected,
    shape: Shape,
    path: Schedule,
    windows: usize,
    copies: Vec<Image>,
    totals: [Totals; 2],
) -> Sample {
    Sample {
        case: Case {
            repeat: 0,
            path,
            shape,
        },
        wire_sha256: "a".repeat(64),
        start_ns: 1,
        steps: (0..windows).map(|g| step(h, g)).collect(),
        abandoned_ns: 100,
        drained_ns: 200,
        reopen_ns: 1,
        totals,
        copies,
        cuts: h.cuts.clone(),
        recovered: h.cuts.clone(),
        views_sha256: h.views_sha256.clone(),
        reopened_views_sha256: h.views_sha256.clone(),
        live_retries_sha256: String::new(),
        retry: Value::Null,
        reopened_head: h.runs[windows - 1].tip["digest"]
            .as_str()
            .unwrap()
            .to_owned(),
    }
}

fn totals(member: usize, charge: (u64, u64)) -> Totals {
    Totals {
        member: u8::try_from(member).unwrap(),
        ledger_end: charge.0,
        ledger_bytes: charge.1,
        ledger_growth: 0,
        projection_growth: 0,
        catalog_commits: 0,
        owner_commits: 0,
        installed: 0,
        proof_through: 0,
        folds: 0,
        seals: 0,
        active_files: vec![],
        retired: 0,
        retire_ns: 0,
    }
}

fn test_letter(verdict: &str) -> &'static str {
    match verdict {
        "Committed" => "C",
        "Exists" => "E",
        "ReadOnly" => "R",
        "Conflict" => "F",
        "Policy" => "P",
        other => panic!("unexpected verdict {other}"),
    }
}

fn slice_rows(run: &Run) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for i in 0..WIDTH {
        let canonical = serde_json::to_string(&run.inputs[i])?;
        let digest = sha256_hex(canonical.as_bytes());
        let verdict = test_letter(run.claims[i].1);
        let payload = format!("Q69:{verdict}:{digest}:{canonical}");
        let head = run.heads[i]["digest"].as_str().unwrap();
        rows.push(json!({
            "entity": format!("vote/{head}"),
            "event_time": null,
            "operation": {"kind": "put", "payload": payload}
        }));
    }
    Ok(rows)
}

fn inline_charges(
    s: &Sample,
    h: &Expected,
    cfg: &Value,
    volumes: &[Option<Value>; 2],
    slices: bool,
) -> [(u64, u64); 2] {
    std::array::from_fn(|id| {
        let owners = volumes[id].as_ref().unwrap();
        let mut seq = 3;
        let mut bytes = 0;
        for g in 0..s.steps.len() {
            let run = &h.runs[g];
            let mut entries = if slices {
                slice_rows(run).unwrap()
            } else {
                ballots(run, Arm::InlineSeal).unwrap()
            };
            let mut row = state(s, h, cfg, id, owners, g).unwrap();
            row["accepted"] = json!({"term":2,"next":run.tip,"prefix":&run.heads[..WIDTH-1]});
            entries.push(put("quorum/v1", &row).unwrap());
            seq += 1;
            bytes += charge(&format!("write/{seq}"), &entries).unwrap();
            let mut proof = certificates(run).unwrap();
            proof.push(put("quorum/v1", &state(s, h, cfg, id, owners, g + 1).unwrap()).unwrap());
            seq += 1;
            bytes += charge(&format!("write/{seq}"), &proof).unwrap();
        }
        (seq, bytes)
    })
}

fn expected_readback(h: &Expected, slices: bool, member: u8) -> Readback {
    let mut payload_bytes = 0u64;
    let mut input_bytes = 0u64;
    let mut inputs = Vec::new();
    let mut values = 0u64;
    for run in &h.runs[..WINDOWS] {
        let complete = if slices {
            Vec::new()
        } else {
            ballots(run, Arm::InlineSeal).unwrap()
        };
        for i in 0..WIDTH {
            let canonical = serde_json::to_string(&run.inputs[i]).unwrap();
            let payload_len = if slices {
                let digest = sha256_hex(canonical.as_bytes());
                let verdict = test_letter(run.claims[i].1);
                format!("Q69:{verdict}:{digest}:{canonical}").len()
            } else {
                complete[i]["operation"]["payload"].as_str().unwrap().len()
            };
            payload_bytes += payload_len as u64;
            input_bytes += canonical.len() as u64;
            inputs.extend_from_slice(canonical.as_bytes());
            values += 1;
        }
    }
    assert_eq!(values, VALUES);
    Readback {
        member,
        values,
        payload_bytes,
        input_bytes,
        input_sha256: sha256_hex(&inputs),
    }
}

fn copy_readback(rb: &Readback) -> Readback {
    Readback {
        member: rb.member,
        values: rb.values,
        payload_bytes: rb.payload_bytes,
        input_bytes: rb.input_bytes,
        input_sha256: rb.input_sha256.clone(),
    }
}

fn fixture(
    shape: Shape,
    slices: bool,
) -> (Expected, Sample, Value, [Option<Value>; 2], [Readback; 2]) {
    let h = expected(DOMAIN, shape).unwrap();
    let cfg = config(DOMAIN);
    let owners = owners();
    let volumes = [Some(owners.clone()), Some(owners)];
    let mut s = sample(
        &h,
        shape,
        Schedule::InlineSeal,
        WINDOWS,
        Vec::new(),
        [totals(0, (0, 0)), totals(1, (0, 0))],
    );
    let charges = inline_charges(&s, &h, &cfg, &volumes, slices);
    s.totals = [totals(0, charges[0]), totals(1, charges[1])];
    let rb = [
        expected_readback(&h, slices, 0),
        expected_readback(&h, slices, 1),
    ];
    (h, s, cfg, volumes, rb)
}

#[test]
fn layout_vote_headers_match_slice_and_complete_allowances() {
    for (name, expected) in [
        ("Committed", "C"),
        ("Exists", "E"),
        ("ReadOnly", "R"),
        ("Conflict", "F"),
        ("Policy", "P"),
    ] {
        assert_eq!(letter(name).unwrap(), expected);
    }
    assert!(letter("Other").is_err());
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = expected(DOMAIN, shape).unwrap();
        for run in &h.runs[..WINDOWS] {
            let mut sliced = Stats::default();
            let rows = votes(run, true, &mut sliced).unwrap();
            assert_eq!(rows.len(), WIDTH);
            assert_eq!(sliced.values, WIDTH as u64);
            for i in 0..WIDTH {
                let canonical = serde_json::to_string(&run.inputs[i]).unwrap();
                let digest = sha256_hex(canonical.as_bytes());
                let verdict = test_letter(run.claims[i].1);
                let payload = format!("Q69:{verdict}:{digest}:{canonical}");
                let stored = rows[i]["operation"]["payload"].as_str().unwrap();
                assert_eq!(stored, payload);
                assert_eq!(stored.len() - canonical.len(), SLICE_HEADER);
                assert!(stored.starts_with("Q69:"));
                assert_eq!(
                    rows[i]["entity"],
                    json!(format!("vote/{}", run.heads[i]["digest"].as_str().unwrap()))
                );
            }
            let mut complete = Stats::default();
            let rows = votes(run, false, &mut complete).unwrap();
            assert_eq!(rows.len(), WIDTH);
            assert_eq!(complete.values, WIDTH as u64);
            for i in 0..WIDTH {
                let canonical = serde_json::to_string(&run.inputs[i]).unwrap();
                let payload = rows[i]["operation"]["payload"].as_str().unwrap();
                let header = payload.len().checked_sub(canonical.len()).unwrap();
                assert!(header > 0 && header <= COMPLETE_HEADER);
                assert!(payload.contains(&canonical));
            }
        }
    }
}

#[test]
fn slices_charge_delta_and_readback_follow_oracle_inputs() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let (h, s, cfg, volumes, complete_rb) = fixture(shape, false);
        layout_ledger(&s, &h, &cfg, &volumes, false, &complete_rb).unwrap();
        let (h2, s2, cfg2, volumes2, slice_rb) = fixture(shape, true);
        layout_ledger(&s2, &h2, &cfg2, &volumes2, true, &slice_rb).unwrap();
        let mut raw = Vec::new();
        let mut input_bytes = 0u64;
        for run in &h.runs[..WINDOWS] {
            for input in &run.inputs[..WIDTH] {
                let canonical = serde_json::to_string(input).unwrap();
                raw.extend_from_slice(canonical.as_bytes());
                input_bytes += canonical.len() as u64;
            }
        }
        let digest = sha256_hex(&raw);
        for id in 0..2 {
            assert_eq!(s.totals[id].ledger_end, 9);
            assert_eq!(s2.totals[id].ledger_end, 9);
            assert!(s.totals[id].ledger_bytes > s2.totals[id].ledger_bytes);
            let complete = inline_charges(&s, &h, &cfg, &volumes, false);
            let slices = inline_charges(&s2, &h2, &cfg2, &volumes2, true);
            assert_eq!(
                s.totals[id].ledger_bytes - s2.totals[id].ledger_bytes,
                complete[id].1 - slices[id].1
            );
            for rb in [&complete_rb[id], &slice_rb[id]] {
                assert_eq!(usize::from(rb.member), id);
                assert_eq!(rb.values, 24);
                assert_eq!(rb.input_bytes, input_bytes);
                assert_eq!(rb.input_sha256, digest);
            }
            assert_eq!(
                slice_rb[id].payload_bytes - slice_rb[id].input_bytes,
                24 * SLICE_HEADER as u64
            );
            assert!(complete_rb[id].payload_bytes > slice_rb[id].payload_bytes);
        }
        assert!(layout_ledger(&s2, &h2, &cfg2, &volumes2, false, &slice_rb).is_err());
        assert!(layout_ledger(&s, &h, &cfg, &volumes, true, &complete_rb).is_err());
    }
}

#[test]
fn adverse_readback_evidence_is_rejected() {
    for slices in [false, true] {
        let (h, s, cfg, volumes, rb) = fixture(Shape::Guarded, slices);
        layout_ledger(&s, &h, &cfg, &volumes, slices, &rb).unwrap();
        let reject = |r: &[Readback; 2]| {
            assert!(layout_ledger(&s, &h, &cfg, &volumes, slices, r).is_err());
        };
        let altered = |f: fn(&mut Readback)| {
            let mut r = [copy_readback(&rb[0]), copy_readback(&rb[1])];
            f(&mut r[0]);
            reject(&r);
        };
        altered(|r| r.member = 1);
        altered(|r| r.values = 23);
        altered(|r| r.values = 25);
        altered(|r| r.payload_bytes += 1);
        altered(|r| r.payload_bytes -= 1);
        altered(|r| r.input_bytes += 1);
        altered(|r| r.input_bytes -= 1);
        altered(|r| r.input_sha256 = "0".repeat(64));

        let mut second = [copy_readback(&rb[0]), copy_readback(&rb[1])];
        second[1].member = 0;
        reject(&second);
        let mut mixed = [copy_readback(&rb[0]), copy_readback(&rb[1])];
        mixed[1] = expected_readback(&h, !slices, 1);
        reject(&mixed);
    }
}

#[test]
fn changed_votes_and_header_bounds_are_rejected() {
    let (mut h, s, cfg, volumes, rb) = fixture(Shape::Guarded, true);
    h.runs[0].claims[0].1 = "Conflict";
    assert!(layout_ledger(&s, &h, &cfg, &volumes, true, &rb).is_err());

    let (mut h, s, cfg, volumes, rb) = fixture(Shape::Reply, true);
    h.runs[0].inputs[0]["actor"] = json!(1);
    assert!(layout_ledger(&s, &h, &cfg, &volumes, true, &rb).is_err());

    let (mut h, s, cfg, volumes, rb) = fixture(Shape::Guarded, false);
    h.runs[1].commands[2]["request"]["action"]["Checked"]["verdict"] = json!("Policy");
    h.runs[1].claims[2].1 = "Policy";
    h.runs[1].plan["outcomes"][2]["verdict"] = json!("Policy");
    assert!(layout_ledger(&s, &h, &cfg, &volumes, false, &rb).is_err());

    let (mut h, s, cfg, volumes, rb) = fixture(Shape::Guarded, true);
    h.runs[0].heads[0].as_object_mut().unwrap().remove("digest");
    assert!(layout_ledger(&s, &h, &cfg, &volumes, true, &rb).is_err());

    let (mut h, s, cfg, volumes, rb) = fixture(Shape::Guarded, true);
    h.runs[0].heads[0]["digest"] = json!("a".repeat(65));
    assert!(layout_ledger(&s, &h, &cfg, &volumes, true, &rb).is_err());

    let (mut h, _, _, _, _) = fixture(Shape::Guarded, true);
    h.runs[0].claims[0].1 = "Bogus";
    h.runs[0].plan["outcomes"][0]["verdict"] = json!("Bogus");
    assert!(votes(&h.runs[0], true, &mut Stats::default()).is_err());

    let (mut h, mut s, cfg, volumes, _) = fixture(Shape::Guarded, false);
    h.runs[0].commands[0]["padding"] = json!("x".repeat(600));
    let charges = inline_charges(&s, &h, &cfg, &volumes, false);
    s.totals = [totals(0, charges[0]), totals(1, charges[1])];
    let rb = [
        expected_readback(&h, false, 0),
        expected_readback(&h, false, 1),
    ];
    assert!(layout_ledger(&s, &h, &cfg, &volumes, false, &rb).is_err());
}

#[test]
fn q69_rows_reject_incomplete_or_malformed_run_binding() {
    let h = expected(DOMAIN, Shape::Guarded).unwrap();
    assert_eq!(q69_rows(&h.runs[0]).unwrap().len(), WIDTH);

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].inputs.pop();
    assert!(q69_rows(&h.runs[0]).is_err());

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].heads.pop();
    assert!(q69_rows(&h.runs[0]).is_err());

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].heads[0].as_object_mut().unwrap().remove("digest");
    assert!(q69_rows(&h.runs[0]).is_err());

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].heads[0]["digest"] = json!("a".repeat(65));
    assert!(q69_rows(&h.runs[0]).is_err());

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].claims[0].1 = "Conflict";
    assert!(q69_rows(&h.runs[0]).is_err());

    let mut h = expected(DOMAIN, Shape::Guarded).unwrap();
    h.runs[0].claims[0].1 = "Bogus";
    h.runs[0].plan["outcomes"][0]["verdict"] = json!("Bogus");
    assert!(q69_rows(&h.runs[0]).is_err());
}

#[test]
fn control_and_grant_keep_original_ballots_and_legacy_ledger() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = expected(DOMAIN, shape).unwrap();
        for run in &h.runs[..WINDOWS] {
            let mut stats = Stats::default();
            let rows = votes(run, false, &mut stats).unwrap();
            assert_eq!(rows, ballots(run, Arm::InlineSeal).unwrap());
        }
        let (h, s, cfg, volumes, rb) = fixture(shape, false);
        layout_ledger(&s, &h, &cfg, &volumes, false, &rb).unwrap();
        ledger(&s, &h, &cfg, &volumes).unwrap();

        let (h, mut s, cfg, volumes, rb) = fixture(shape, false);
        s.totals[0].ledger_bytes += 1;
        assert!(ledger(&s, &h, &cfg, &volumes).is_err());
        assert!(layout_ledger(&s, &h, &cfg, &volumes, false, &rb).is_err());

        let (h, s, cfg, volumes, rb) = fixture(shape, true);
        layout_ledger(&s, &h, &cfg, &volumes, true, &rb).unwrap();
        assert!(ledger(&s, &h, &cfg, &volumes).is_err());
        assert!(layout_ledger(&s, &h, &cfg, &volumes, false, &rb).is_err());
    }
}
