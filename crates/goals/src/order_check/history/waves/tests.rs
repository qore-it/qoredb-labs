use super::*;
use qoredb_goals::order;
use qoredb_goals::order::wave::Shape;

fn sample() -> [u8; 16] {
    [5; 16]
}

#[test]
fn open_generates_three_runs_and_every_application_prefix() {
    let e = expected(sample(), Shape::Open).unwrap();
    assert_eq!(e.runs.len(), 3);
    assert_eq!(e.pins.len(), 25);
    assert_eq!(e.cuts.len(), 25);
    assert_eq!(e.calls.len(), 3);
    assert!(e.calls.iter().all(Vec::is_empty));
    assert_eq!((e.trains.len(), e.singles.len(), e.offers.len()), (1, 3, 3));
    assert!(e.runs.iter().all(|run| {
        run.inputs.len() == 8
            && run.keys.len() == 8
            && run.receipts.len() == 8
            && run.useful == 8 * 4 * 472
    }));
    assert_eq!(e.pins[0]["group"], 0);
    assert_eq!(e.pins[24]["through"], 24);
    assert_eq!(e.pins[24]["checkpoint"], 26);
    assert_ne!(e.cuts[8], e.cuts[9]);
    assert_eq!(e.runs[1].parent["slot"], 8);
    assert_eq!(e.runs[2].parent["slot"], 16);
}

#[test]
fn guarded_conflicts_keep_the_cut_and_branch_head_fixed() {
    let e = expected(sample(), Shape::Guarded).unwrap();
    for g in [1, 2] {
        let claims: Vec<_> = e.runs[g].claims.iter().map(|claim| claim.1).collect();
        assert_eq!(&claims[..3], &["Conflict", "Exists", "ReadOnly"]);
        assert_eq!(e.runs[g].useful, 5 * 4 * 472);
    }
    assert_eq!(e.cuts[9], e.cuts[8]);
    assert_eq!(e.cuts[10], e.cuts[9]);
    assert_eq!(e.cuts[11], e.cuts[10]);
    assert_ne!(e.cuts[12], e.cuts[11]);
    assert_eq!(e.pins[9]["through"], 9);
    assert_ne!(e.pins[9]["commitment"], e.pins[8]["commitment"]);
}

#[test]
fn reply_binds_each_group_to_the_previous_reply_pin() {
    let e = expected(sample(), Shape::Reply).unwrap();
    assert!(e.trains.is_empty());
    assert!(e.calls[0].is_empty());
    assert_eq!(e.calls[1].len(), 9);
    assert_eq!(e.calls[2].len(), 9);
    let (call, answer) = &e.calls[1][1];
    assert_eq!(call["Observe"][3], 0);
    assert_eq!(call["Observe"][4], "Latest");
    assert_eq!(
        answer["Answer"]["Point"]["document"]["id"]["transaction"],
        1
    );
    let prior = order::payload(0, 0, 472);
    assert_eq!(
        answer["Answer"]["Point"]["document"]["edit"]["Put"].as_str(),
        Some(prior.as_str())
    );
    for run in &e.runs {
        assert_eq!(
            run.inputs[0]["writes"][0]["edit"]["Put"].as_str(),
            Some(prior.as_str())
        );
    }
    assert_eq!(e.runs[1].inputs[0]["base"]["cut"], e.pins[8]);
    let (call, _) = &e.calls[2][1];
    assert_eq!(call["Observe"][0]["slot"], 16);
    assert_eq!(call["Observe"][3], 16);
    assert_eq!(e.runs[2].inputs[0]["base"]["cut"], e.pins[16]);
}
