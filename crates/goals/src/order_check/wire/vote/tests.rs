use super::*;
use crate::order_check::tests::sample;

fn exchange(member: usize, start: u64, end: u64, vote: Option<VoteTimes>) -> Pair {
    Pair {
        member,
        call: Value::Null,
        reply: Value::Null,
        start,
        end,
        bytes: 0,
        vote,
        probing: None,
        cut: None,
    }
}

pub(super) fn example() -> (Sample, Vec<Pair>) {
    let case = Case {
        arm: Arm::BallotDraft,
        wide: false,
        repeat: 1,
        bytes: 472,
        race: false,
    };
    let h = history::build([3; 16], case, Study::Vote).unwrap();
    let a = VoteTimes {
        validation: [6, 10],
        prepared: 15,
        ledger: [20, 65],
        draft: Some([17, 40]),
    };
    let b = VoteTimes {
        validation: [10, 14],
        prepared: 23,
        ledger: [26, 41],
        draft: Some([32, 56]),
    };
    let ops = vec![
        exchange(0, 5, 70, Some(a)),
        exchange(1, 7, 65, Some(b)),
        exchange(2, 8, 10, None),
        exchange(0, 80, 90, None),
        exchange(1, 82, 95, None),
    ];
    (sample(case, &h), ops)
}

#[test]
fn deleting_ledger_time_cannot_delete_private_work_or_add_parallel_waits() {
    let (s, mut ops) = example();
    let v = prices(&ops, &s, 3).unwrap();
    assert_eq!(
        (v.before, v.vote, v.confirm, v.apply, v.exit),
        (5, 65, 10, 15, 5)
    );
    assert_eq!((v.joint_drafts, v.overlap), (2, 29));
    // Finishes at 45 and 59 after removing only exclusive ledger work.
    assert_eq!(v.without_ledger, 89);
    assert_eq!(v.kernel, 37);
    ops[2].end = 68;
    assert_eq!(prices(&ops, &s, 3).unwrap().without_ledger, 98);
    ops[0].vote.as_mut().unwrap().draft = Some([18, 69]);
    assert_eq!(prices(&ops, &s, 3).unwrap().without_ledger, 100);
}

#[test]
fn timing_cannot_cross_rounds_or_belong_to_another_mode() {
    let (mut s, mut ops) = example();
    s.case.arm = Arm::Ballot;
    assert!(prices(&ops, &s, 3).is_err());
    s.case.arm = Arm::BallotDraft;
    ops[2].vote = ops[0].vote;
    assert!(prices(&ops, &s, 3).is_err());
    ops[2].vote = None;
    let original = ops[0].vote.unwrap();
    for t in [
        VoteTimes {
            validation: [0, 8],
            ..original
        },
        VoteTimes {
            prepared: 6,
            ..original
        },
        VoteTimes {
            ledger: [12, 24],
            ..original
        },
        VoteTimes {
            ledger: [25, u64::MAX],
            ..original
        },
        VoteTimes {
            draft: Some([19, 73]),
            ..original
        },
        VoteTimes {
            draft: Some([17, 15]),
            ..original
        },
    ] {
        ops[0].vote = Some(t);
        assert!(prices(&ops, &s, 3).is_err());
    }
    ops[0].vote = Some(original);
    ops[3].start = 69;
    assert!(prices(&ops, &s, 3).is_err());
}

#[test]
fn replay_binds_the_absent_call_both_voters_and_the_learned_order() {
    let (s, ops) = example();
    let h = history::build([3; 16], s.case, Study::Vote).unwrap();
    let r = &h.target;
    let cfg = json!({"domain":[3,3],"design":"Complete"});
    let mut packets: Vec<_> = ops
        .iter()
        .enumerate()
        .map(|(index, op)| {
            let (call, value) = if index < 3 {
                (
                    json!({"Ballot":[r.parent,r.inputs,true]}),
                    json!({"Certified":[r.tip,r.plan]}),
                )
            } else {
                (
                    json!({"LearnRun":[r.tip,[0,1]]}),
                    json!({"Closed":[r.tip,r.receipts]}),
                )
            };
            let member = op.member;
            let response = json!({"member":member,"config":cfg,"term":2,"value":{"Ok":value}});
            Exchange {
                start_ns: op.start,
                finish_ns: op.end,
                vote: op.vote,
                probing: None,
                cut: None,
                request: json!({"member":member,"config":cfg,"term":2,"call":call}).to_string(),
                response: (member != 2).then(|| response.to_string()),
            }
        })
        .collect();
    let replay = |trace: &[Exchange]| {
        let mut volumes = [Some(json!([[0], [1]])), Some(json!([[2], [3]]))];
        verify(trace, &s, &cfg, &h, &mut volumes)
    };
    let expected = packets
        .iter()
        .map(|p| 4 + p.request.len() + p.response.as_ref().map_or(0, |x| 4 + x.len()))
        .sum::<usize>();
    let bill = replay(&packets).unwrap();
    assert_eq!(bill.order, expected as u64);
    assert_eq!(bill.vote.unwrap().without_ledger, 89);
    assert!(replay(&packets[..4]).is_err());
    let absent = packets.remove(2);
    assert!(replay(&packets).is_err());
    packets.insert(2, absent);
    for (i, field) in [(2, "input"), (0, "member"), (3, "votes")] {
        let original = packets[i].request.clone();
        let mut altered: Value = serde_json::from_str(&original).unwrap();
        match field {
            "input" => altered["call"]["Ballot"][1][0]["id"] = json!(900),
            "member" => altered["member"] = json!(1),
            _ => altered["call"]["LearnRun"][1] = json!([0, 0]),
        }
        packets[i].request = altered.to_string();
        assert!(replay(&packets).is_err());
        packets[i].request = original;
    }
    for i in [0, 4] {
        let original = packets[i].response.take().unwrap();
        let mut altered: Value = serde_json::from_str(&original).unwrap();
        let ok = &mut altered["value"]["Ok"];
        if i == 0 {
            ok["Certified"][1]["outcomes"][1]["verdict"] = json!("Conflict");
        } else {
            ok["Closed"][1][0]["events"] = json!(0);
        }
        packets[i].response = Some(altered.to_string());
        assert!(replay(&packets).is_err());
        packets[i].response = Some(original);
    }
}

#[test]
fn resumed_subscription_must_include_the_empty_filtered_page() {
    for c in order::vote_schedule() {
        let h = history::build([8; 16], c, Study::Vote).unwrap();
        let mut s = sample(c, &h);
        validate(&s, c, &h).unwrap();
        let pages = s.lagging_pages.as_mut().unwrap();
        assert_eq!(pages.len(), if c.race { 5 } else { 4 });
        if c.race {
            assert_eq!(pages[1], sha256_hex(b"[]"));
            assert_eq!(h.target.inputs[3]["reads"][1]["key"], 42);
        }
        pages.remove(1);
        assert!(validate(&s, c, &h).is_err());
    }
}
