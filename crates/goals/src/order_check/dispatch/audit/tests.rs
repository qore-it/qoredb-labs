use super::live;
use super::*;
use order::dispatch::{Probe, Span};
use qoredb_goals::canonical::digest_of;

fn exchange(member: u8, call: Value, start: u64, finish: u64, response: bool) -> Exchange {
    Exchange {
        start_ns: start,
        finish_ns: finish,
        request: json!({"member": member, "call": call}).to_string(),
        response: response.then(|| json!({"ok": true}).to_string()),
        vote: None,
        probing: None,
        cut: None,
    }
}

#[test]
fn fanout_rounds_are_contiguous_and_member_ascending() {
    let mut trace = [
        exchange(0, json!({"Offer": [1]}), 1, 2, true),
        exchange(1, json!({"Offer": [1]}), 3, 4, true),
        exchange(2, json!({"Offer": [1]}), 5, 6, false),
        exchange(0, json!({"Read": [1, 2, 3]}), 7, 8, true),
        exchange(0, json!({"Publish": [1, 2]}), 9, 10, true),
        exchange(1, json!({"Publish": [1, 2]}), 11, 12, true),
        exchange(0, json!({"LearnRun": [1, 2]}), 13, 14, true),
        exchange(1, json!({"LearnRun": [1, 2]}), 15, 16, true),
    ];
    let entries: Vec<_> = trace
        .iter()
        .map(|item| live::parse_entry(item).unwrap())
        .collect();
    let groups = live::group_entries(&entries).unwrap();
    assert_eq!(groups.len(), 3);
    assert_eq!(
        (groups[0].start, groups[0].len, groups[0].kind),
        (0, 3, live::Kind::Offer)
    );
    assert_eq!(
        (groups[1].start, groups[1].len, groups[1].kind),
        (4, 2, live::Kind::Publish)
    );
    assert_eq!(
        (groups[2].start, groups[2].len, groups[2].kind),
        (6, 2, live::Kind::LearnRun)
    );
    trace[0] = exchange(1, json!({"Offer": [1]}), 1, 2, true);
    trace[1] = exchange(0, json!({"Offer": [1]}), 3, 4, true);
    let entries: Vec<_> = trace
        .iter()
        .map(|item| live::parse_entry(item).unwrap())
        .collect();
    assert!(live::group_entries(&entries).is_ok());
    trace[1] = exchange(1, json!({"Offer": [1]}), 3, 4, true);
    let entries: Vec<_> = trace
        .iter()
        .map(|item| live::parse_entry(item).unwrap())
        .collect();
    assert!(live::group_entries(&entries).is_err());
    let short = [
        live::parse_entry(&exchange(0, json!({"Publish": [1]}), 1, 2, true)).unwrap(),
        live::parse_entry(&exchange(0, json!({"LearnRun": [1]}), 3, 4, true)).unwrap(),
    ];
    assert!(live::group_entries(&short).is_err());
}

#[test]
fn replay_frames_digest_uses_exact_original_strings() {
    let trace = vec![
        exchange(1, json!({"Publish": [1]}), 1, 2, true),
        exchange(0, json!({"Publish": [1]}), 3, 4, true),
    ];
    let entries: Vec<_> = trace
        .iter()
        .map(|item| live::parse_entry(item).unwrap())
        .collect();
    let groups = live::group_entries(&entries).unwrap();
    let expected = digest_of(&vec![
        (0u8, trace[1].request.clone(), trace[1].response.clone()),
        (1u8, trace[0].request.clone(), trace[0].response.clone()),
    ])
    .unwrap();
    assert_eq!(live::frames_digest(&trace, &groups[0]).unwrap(), expected);
    let mut changed = trace;
    changed[1].request = format!(" {}", changed[1].request);
    assert_ne!(live::frames_digest(&changed, &groups[0]).unwrap(), expected);
}

#[test]
fn round_outside_and_probe_charges_are_per_round_and_bounded() {
    let trace = vec![
        exchange(0, json!({"Publish": [1]}), 12, 20, true),
        exchange(1, json!({"Publish": [1]}), 15, 25, true),
    ];
    let entries: Vec<_> = trace
        .iter()
        .map(|item| live::parse_entry(item).unwrap())
        .collect();
    let groups = live::group_entries(&entries).unwrap();
    let digest = live::frames_digest(&trace, &groups[0]).unwrap();
    let span = Span {
        begin: 10,
        end: 30,
        count: 2,
    };
    let mut probe = Probe {
        span: Span {
            begin: 100,
            end: 140,
            count: 2,
        },
        jobs: vec![[105, 110], [120, 135]],
        frames_sha256: digest.clone(),
        cpu_ns: 7,
    };
    let charge = live::validate_round(&trace, &groups[0], &span, &probe).unwrap();
    assert_eq!(
        (
            charge.live_ns,
            charge.outside_ns,
            charge.replay_ns,
            charge.replay_cpu_ns
        ),
        (20, 7, 40, 7)
    );
    probe.span.count = 3;
    assert!(live::validate_round(&trace, &groups[0], &span, &probe).is_err());
    probe.span.count = 2;
    probe.jobs[0] = [110, 105];
    assert!(live::validate_round(&trace, &groups[0], &span, &probe).is_err());
    probe.jobs[0] = [99, 105];
    assert!(live::validate_round(&trace, &groups[0], &span, &probe).is_err());
    probe.jobs[0] = [105, 110];
    probe.frames_sha256 = "0".repeat(64);
    assert!(live::validate_round(&trace, &groups[0], &span, &probe).is_err());
    probe.frames_sha256 = digest;
    probe.cpu_ns = 0;
    assert!(live::validate_round(&trace, &groups[0], &span, &probe).is_err());
    probe.cpu_ns = 7;
    let narrow = Span {
        begin: 10,
        end: 22,
        count: 2,
    };
    assert!(live::validate_round(&trace, &groups[0], &narrow, &probe).is_err());
}

#[test]
fn dispatch_frames_are_capped_before_accumulation() {
    let call = json!({"member": 0,"call":{"Read": [1, 2, 3]}}).to_string();
    let oversized = Exchange {
        start_ns: 1,
        finish_ns: 2,
        request: call,
        response: Some("x".repeat(65_533)),
        vote: None,
        probing: None,
        cut: None,
    };
    assert!(
        matches!(live::parse_entry(&oversized),Err(GoalError::Invalid(s)) if s.contains("frame exceeds reservation"))
    );
    let framed = Exchange {
        start_ns: 1,
        finish_ns: 2,
        request: json!({"member": 0, "call": {"Read": [1, 2, 3]}}).to_string(),
        response: Some("x".repeat(65_532)),
        vote: None,
        probing: None,
        cut: None,
    };
    assert_eq!(live::parse_entry(&framed).unwrap().peak, 65_536);
}

#[test]
fn pending_audit_rejects_non_inline_and_non_reply_samples() {
    let h = history::waves::expected([1; 16], order::wave::Shape::Reply).unwrap();
    let cfg = json!({});
    let guarded = wave_sample(
        order::wave::Case {
            repeat: 0,
            shape: order::wave::Shape::Guarded,
            path: order::wave::Path::InlineSeal,
        },
        1,
        2,
    );
    let mut volumes = [None, None];
    assert!(
        crate::order_check::wire::waves::audit_pending(
            &[],
            &guarded,
            &h,
            &cfg,
            &mut volumes,
            true,
        )
        .is_err()
    );
    let non_inline = wave_sample(
        order::wave::Case {
            repeat: 0,
            shape: order::wave::Shape::Reply,
            path: order::wave::Path::Single,
        },
        1,
        2,
    );
    assert!(
        crate::order_check::wire::waves::audit_pending(
            &[],
            &non_inline,
            &h,
            &cfg,
            &mut [None, None],
            true,
        )
        .is_err()
    );
}

#[test]
fn pending_reply_layout_is_bounded_to_observe_and_seven_views() {
    let view_call = json!({"Read": [{"slot": 8}, 0, {"View": [0, null]}]});
    let view_answer = json!({"Answer": {"View": {"branch": 0, "policy": 0}}});
    let observe_call = json!({"Observe": [{"slot": 8}, 0, {"branch": 0}, 0, "Latest"]});
    let observe_answer = json!({"Answer": {"Point": {"document": null}}});
    let mut calls = vec![
        (view_call.clone(), view_answer.clone()),
        (observe_call, observe_answer),
    ];
    calls.extend((0..7).map(|_| (view_call.clone(), view_answer.clone())));
    crate::order_check::wire::waves::pending_layout(&calls).unwrap();
    let good = calls.clone();
    calls[2].1 = json!({"Answer": {"View": {"branch": 1}}});
    assert!(crate::order_check::wire::waves::pending_layout(&calls).is_err());
    let mut short = good.clone();
    short.pop();
    assert!(crate::order_check::wire::waves::pending_layout(&short).is_err());
    let mut no_observe = good;
    no_observe[1].0 = view_call;
    assert!(crate::order_check::wire::waves::pending_layout(&no_observe).is_err());
}

fn wave_sample(case: order::wave::Case, start_ns: u64, drained_ns: u64) -> order::wave::Sample {
    order::wave::Sample {
        case,
        wire_sha256: "a".repeat(64),
        start_ns,
        steps: vec![],
        abandoned_ns: start_ns.saturating_add(1),
        drained_ns,
        reopen_ns: 1,
        totals: std::array::from_fn(|i| order::wave::Totals {
            member: i as u8,
            ledger_end: 0,
            ledger_bytes: 0,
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
        }),
        copies: vec![],
        cuts: vec![],
        recovered: vec![],
        views_sha256: String::new(),
        reopened_views_sha256: String::new(),
        live_retries_sha256: String::new(),
        retry: Value::Null,
        reopened_head: String::new(),
    }
}

fn dispatch_sample(
    case: order::dispatch::Case,
    history: order::wave::Sample,
    launch_ns: u64,
    ready_ns: u64,
    elected_ns: u64,
    cpu_ns: u64,
) -> order::dispatch::Sample {
    order::dispatch::Sample {
        case,
        history,
        records: std::array::from_fn(|_| "0".repeat(64)),
        launch_ns,
        ready_ns,
        elected_ns,
        cpu_ns,
        stopped_ns: 30,
        rounds: vec![],
        replay_begin_ns: 40,
        replay_ready_ns: 50,
        replay_end_ns: 60,
        probes: vec![],
    }
}

#[test]
fn check_rejects_changed_history_case_phase_order_and_cpu_before_evidence() {
    let case = order::dispatch::Case {
        repeat: 0,
        shape: order::wave::Shape::Guarded,
        pending: false,
        arm: order::dispatch::Arm::Scoped,
    };
    let history = wave_sample(
        order::wave::Case {
            repeat: 0,
            shape: order::wave::Shape::Open,
            path: order::wave::Path::InlineSeal,
        },
        10,
        20,
    );
    let sample = dispatch_sample(case, history, 1, 2, 3, 5);
    let mut volumes = [None, None];
    assert!(check(Path::new("."), 0, &sample, [1; 16], &mut volumes).is_err());
    let history = wave_sample(case.wave(), 10, 20);
    let bad_phase = dispatch_sample(case, history, 5, 2, 3, 5);
    assert!(check(Path::new("."), 0, &bad_phase, [1; 16], &mut [None, None]).is_err());
    let history = wave_sample(case.wave(), 10, 20);
    let bad_cpu = dispatch_sample(case, history, 1, 2, 3, 0);
    assert!(check(Path::new("."), 0, &bad_cpu, [1; 16], &mut [None, None]).is_err());
}
