use super::*;
use qoredb_goals::order::Meter;

pub(super) fn sample(case: Case, h: &history::History) -> Sample {
    let votes = 3
        + 2
        + 2 * u64::from(case.race)
        + 2 * u64::from(case.arm.staged())
        + u64::from(case.arm == Arm::Log);
    let d = if case.arm.staged() || case.arm.precheck() {
        20
    } else {
        0
    };
    let b = d + 10 * u64::from(case.race);
    Sample {
        case,
        wire_sha256: "0".repeat(64),
        start_ns: 0,
        deposited_ns: d,
        ordering_ns: b,
        selecting_ns: b + 10 * u64::from(case.arm == Arm::Log),
        ack_ns: 100,
        drained_ns: 110,
        reopen_ns: 1,
        voters: std::array::from_fn(|n| {
            let k = u64::from(case.arm.staged());
            let r = (4 - n as u64) * k;
            Meter {
                member: n as u8,
                ledger_start: 3,
                frame_growth: None,
                ledger_ack: votes - u64::from(case.arm.carry()),
                ledger_end: votes,
                ledger_bytes: 100_000,
                ledger_growth: 5000,
                projection_growth: 5000,
                ack_debt: 8,
                end_debt: 0,
                carried: 8 * u64::from(case.arm.carry()),
                installed: u64::from(case.race),
                writes: 8 * k,
                written_bytes: h.target.input_bytes * k,
                reads: 8 * r,
                read_bytes: r * h.target.input_bytes,
            }
        }),
        outcomes: h.target.plan["outcomes"].clone(),
        retried: h.target.plan["outcomes"].clone(),
        head: h.target.tip["digest"].as_str().unwrap().into(),
        reopened_head: h.target.tip["digest"].as_str().unwrap().into(),
        cuts: h.cuts.clone(),
        recovered_cuts: h.cuts.clone(),
        lagging_pages: h.lagging.clone(),
    }
}

#[test]
fn every_arm_pays_the_same_position_and_workload_bills() {
    let cases = order::schedule();
    assert_eq!(cases.len(), 150);
    for c in cases {
        let h = history::build([1; 16], c, Study::Late).unwrap();
        let mut s = sample(c, &h);
        validate(&s, c, &h).unwrap();
        assert_eq!(
            h.target.useful,
            if c.race { 9440 } else { 32 * c.bytes as u64 }
        );
        assert_eq!(s.cuts.len(), 9 + usize::from(c.race));
        s.voters[0].ledger_ack += 1;
        assert!(validate(&s, c, &h).is_err());
    }
}

#[test]
fn late_race_cannot_suppress_the_competing_write_or_the_denied_outcomes() {
    let c = Case {
        arm: Arm::LateCarry,
        wide: false,
        repeat: 0,
        race: true,
        bytes: 472,
    };
    let h = history::build([3; 16], c, Study::Late).unwrap();
    let mut s = sample(c, &h);
    assert_eq!(
        &h.target.claims.iter().map(|p| p.1).collect::<Vec<_>>()[..4],
        &["Conflict", "Exists", "ReadOnly", "Committed"]
    );
    assert_eq!(s.cuts[1], s.cuts[4]);
    assert_ne!(s.cuts[4], s.cuts[5]);
    s.retried[0]["verdict"] = json!("Committed");
    assert!(validate(&s, c, &h).is_err());
    s.retried = s.outcomes.clone();
    s.voters[0].read_bytes -= 1;
    assert!(validate(&s, c, &h).is_err());
    s = sample(c, &h);
    s.recovered_cuts.swap(1, 5);
    assert!(validate(&s, c, &h).is_err());
    s = sample(c, &h);
    s.selecting_ns = 101;
    assert!(validate(&s, c, &h).is_err());
}

#[test]
fn generated_workload_and_reserved_budget_are_not_a_service_claim() {
    let c = Case {
        arm: Arm::Carry,
        wide: false,
        repeat: 0,
        race: false,
        bytes: 472,
    };
    let h = history::build([4; 16], c, Study::Late).unwrap();
    let s = sample(c, &h);
    let w = wire::Wire {
        total: 1000,
        selection: 1000,
        order: 1000,
        residual_ns: 50,
        overlap_ns: 0,
        vote: None,
    };
    let observed = analyze(&[(&s, &w)], h.target.useful);
    assert_eq!(observed["serial_budget_ns"], 120832);
    assert_eq!(observed["medians"]["residual_ns"], 50);
    assert_eq!(observed["order_fits"], 1);
}

#[test]
fn reject_redirected_oversized_and_unpinned_evidence() {
    let t = tempfile::tempdir().unwrap();
    let good = t.path().join("good");
    let bad = t.path().join("bad");
    fs::write(&good, b"evidence").unwrap();
    let digest = sha256_hex(b"evidence");
    std::os::unix::fs::symlink(&good, &bad).unwrap();
    assert!(pinned(&bad, &digest, 8).is_err());
    assert!(pinned(&good, &digest, 7).is_err());
    assert_eq!(pinned(&good, &digest, 8).unwrap(), b"evidence");
    fs::write(&good, b"Evidence").unwrap();
    assert!(pinned(&good, &digest, 8).is_err());
}

#[test]
fn transcript_must_bind_every_deposit_and_complete_both_majority_rounds() {
    let c = Case {
        arm: Arm::LateCarry,
        wide: false,
        repeat: 0,
        race: false,
        bytes: 32,
    };
    let h = history::build([7; 16], c, Study::Late).unwrap();
    let s = sample(c, &h);
    let cfg = json!({"domain":[7,7],"design":"Complete"});
    let mut ops = vec![];
    let mut push = |member: usize, time: u64, call: Value, value: Value| {
        let packet = json!({"member":member,"config":cfg,"term":2,"call":call});
        let reply = json!({"member":member,"config":cfg,"term":2,"value":{"Ok":value}});
        ops.push(Exchange {
            start_ns: time,
            finish_ns: time + 1,
            request: packet.to_string(),
            response: (member != 2).then(|| reply.to_string()),
            vote: None,
            probing: None,
            cut: None,
        });
    };
    let run = &h.target;
    for time in [1, 3, 21] {
        if time == 21 {
            for index in [0, 4] {
                let key = qoredb_goals::canonical::digest_of(&&run.keys[index..index + 4]).unwrap();
                for id in [0, 1] {
                    push(
                        id,
                        8,
                        json!({"DepositInputs":[h.initial,&run.inputs[index..index+4]]}),
                        json!({"Deposited":key}),
                    );
                }
            }
        }
        for member in 0..3 {
            let owners = [[member as u8; 16]; 2];
            let ids = [owners[0], [member as u8 + 10; 16]];
            let state = json!({"config":cfg,"member":member,"term":2,"head":h.initial,"accepted":null,"volumes":ids});
            push(member, time, json!("Inspect"), json!({"Status":[state,0]}));
        }
    }
    push(
        0,
        30,
        json!({"BindInputs":[h.initial,run.keys]}),
        json!({"Bound":[run.plan,run.tip]}),
    );
    for member in 0..2 {
        push(
            member,
            40,
            json!({"VoteInputs":[h.initial,run.tip,run.claims]}),
            json!({"Voted":run.tip}),
        );
    }
    for member in 0..2 {
        push(
            member,
            50,
            json!({"LearnRun":[run.tip,[0,1]]}),
            json!({"Closed":[run.tip,run.receipts]}),
        );
    }
    let replay = |items: &[Exchange]| wire::verify(items, &s, &cfg, &h, &mut [None, None]);
    let costs = replay(&ops).unwrap();
    assert_eq!(costs.residual_ns, 78);
    assert!(costs.total > costs.order);
    assert!(replay(&ops[..ops.len() - 1]).is_err());
    ops.swap(14, 16);
    assert!(replay(&ops).is_err());
    ops.swap(14, 16);
    let before = ops[14].request.clone();
    ops[14].request = before.replace(&run.keys[0], &run.keys[1]);
    assert!(replay(&ops).is_err());
    ops[14].request = before;
    ops[6].response = ops[8].response.clone();
    assert!(replay(&ops).is_err());
}
