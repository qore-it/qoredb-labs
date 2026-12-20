use super::*;
use order::wave::{Case, Path as Schedule, Sample, Totals};

mod one_step;
use one_step::one_step;

fn cfg(domain: [u8; 16]) -> Value {
    json!({"domain":domain,"generation":1,"design":"Complete","placement":[10,20,30]})
}

fn minimal_sample(shape: Shape) -> Sample {
    Sample {
        case: Case {
            repeat: 0,
            path: Schedule::InlineSeal,
            shape,
        },
        wire_sha256: "a".repeat(64),
        start_ns: 1,
        steps: vec![],
        abandoned_ns: 2,
        drained_ns: 3,
        reopen_ns: 1,
        totals: std::array::from_fn(|i| Totals {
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

#[test]
fn nonces_start_after_the_recorded_initial_starts() {
    assert_eq!(first_nonce(Shape::Reply), 10);
    for shape in [Shape::Open, Shape::Guarded, Shape::Abandon] {
        assert_eq!(first_nonce(shape), 26);
    }
}

#[test]
fn only_view_queries_are_joined() {
    let view = json!({"Read":[{"slot":0},0,{"View":[0,null]}]});
    let follow = json!({"Read":[{"slot":0},0,{"Follow":[{}, {}, 8]}]});
    assert!(is_view(&view));
    assert!(!is_view(&follow));
    assert!(!is_view(&json!({"Observe":[{"slot":0},0,{},0,"Latest"]})));
    assert!(!is_view(&json!("Inspect")));
}

#[test]
fn slices_encode_canonical_inputs_lengths_padding_and_bound() {
    let h = history::waves::expected([5; 16], Shape::Guarded).unwrap();
    let run = &h.runs[0];
    let (call, padded) = slices(run).unwrap();
    assert_eq!(call["Slices"][0], run.parent);
    let body = &call["Slices"][1];
    assert_eq!(body.as_object().unwrap().len(), 3);
    let lengths: [u16; WIDTH] = serde_json::from_value(body["lengths"].clone()).unwrap();
    let expected: Vec<String> = run
        .inputs
        .iter()
        .map(|input| serde_json::to_string(input).unwrap())
        .collect();
    let data = expected.concat();
    assert_eq!(body["data"], json!(data));
    assert_eq!(
        lengths.iter().map(|n| usize::from(*n)).collect::<Vec<_>>(),
        expected.iter().map(String::len).collect::<Vec<_>>()
    );
    let pad = data.len().div_ceil(4096) * 4096;
    assert_eq!(padded, pad as u64);
    let mut bytes = data.into_bytes();
    bytes.resize(pad, 0);
    assert_eq!(body["stamp"], json!(sha256_hex(&bytes)));
    let config = cfg([5; 16]);
    let pair = |member| Pair {
        member,
        call: call.clone(),
        reply: Value::Null,
        start: 1,
        end: 2,
        bytes: 0,
        vote: None,
        probing: None,
        cut: None,
    };
    slices_bound(&pair(0), &config, padded).unwrap();
    let zero_lengths = vec![0u16; WIDTH];
    let huge = json!({"Slices":[&run.parent,{"lengths":zero_lengths,"stamp":"x","data":"a".repeat(5000)}]});
    let mut bad = pair(0);
    bad.call = huge;
    assert!(slices_bound(&bad, &config, 0).is_err());
}

struct GrantFixture {
    h: history::waves::Expected,
    sample: Sample,
    config: Value,
    owners: Value,
    view: Value,
    call: Value,
    answer: Value,
    statuses: [Value; 2],
}

impl GrantFixture {
    fn new(shape: Shape) -> Self {
        let h = history::waves::expected([6; 16], shape).unwrap();
        let sample = minimal_sample(shape);
        let config = cfg([6; 16]);
        let owners = json!([
            [1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1],
            [2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2]
        ]);
        let view = json!({"branch":0,"cut":h.pins[0],"policy":0});
        let call = json!({"Read":[h.runs[0].parent,0,{"View":[0,null]}]});
        let answer = json!({"Answer":{"View":view}});
        let statuses = std::array::from_fn(|m| {
            json!({"config":config,"member":m,"term":2,"head":h.runs[0].parent,
                "accepted":null,"volumes":owners})
        });
        Self {
            h,
            sample,
            config,
            owners,
            view,
            call,
            answer,
            statuses,
        }
    }

    fn ops(&self, nonce: u64) -> Vec<Pair> {
        (0..3)
            .map(|member| Pair {
                member,
                call: json!({"Grant":[self.h.runs[0].parent,0,0,nonce]}),
                reply: if member == 2 {
                    Value::Null
                } else {
                    json!({"Granted":[self.statuses[member],0,nonce,self.view]})
                },
                start: 1 + member as u64,
                end: 2 + member as u64,
                bytes: 0,
                vote: None,
                probing: (member < 2).then(|| json!({"probes":0,"check":null})),
                cut: (member < 2).then(
                    || json!({"resolved":0,"bound_bytes":0,"checked_frames":0,"checked_bytes":0}),
                ),
            })
            .collect()
    }

    fn run(&self, ops: Vec<Pair>) -> Result<u64> {
        let mut volumes = [None, None];
        let mut replay = Replay {
            sample: &self.sample,
            h: &self.h,
            config: &self.config,
            volumes: &mut volumes,
            remaining: &ops,
            after: 0,
            bill: Charges::default(),
            mode: Layout {
                pending: false,
                slices: false,
                grant: true,
            },
            nonce: first_nonce(self.sample.case.shape),
        };
        grant(&mut replay, 0, &self.call, &self.answer, 10)?;
        Ok(replay.nonce)
    }
}

#[test]
fn grant_round_validates_all_members_state_view_nonce_and_absence() {
    let f = GrantFixture::new(Shape::Guarded);
    assert_eq!(f.run(f.ops(26)).unwrap(), 27);

    let mut wrong_nonce = f.ops(26);
    wrong_nonce[0].reply["Granted"][2] = json!(27);
    assert!(f.run(wrong_nonce).is_err());

    let mut wrong_head = f.ops(26);
    wrong_head[1].call["Grant"] = json!([{"slot":9},0,0,26]);
    assert!(f.run(wrong_head).is_err());

    let mut present = f.ops(26);
    present[2].reply = f.ops(26)[0].reply.clone();
    assert!(f.run(present).is_err());

    let mut missing = f.ops(26);
    missing.pop();
    assert!(f.run(missing).is_err());

    let mut status = f.ops(26);
    status[1].reply["Granted"][0]["accepted"] = json!({"term":2});
    assert!(f.run(status).is_err());

    let mut volume = f.ops(26);
    volume[1].reply["Granted"][0]["volumes"] = f.owners.clone();
    volume[1].reply["Granted"][0]["volumes"][1] =
        json!([1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    assert!(f.run(volume).is_err());

    let mut view = f.ops(26);
    view[0].reply["Granted"][3] = json!({"branch":1});
    assert!(f.run(view).is_err());

    let mut actor = f.ops(26);
    actor[0].call = json!({"Grant":[f.h.runs[0].parent,1,0,26]});
    assert!(f.run(actor).is_err());
}

#[test]
fn grant_bounds_request_and_reply_frames() {
    let mut f = GrantFixture::new(Shape::Guarded);
    let huge_domain = [6u8; 16];
    f.config = json!({"domain":huge_domain,"huge":"a".repeat(400)});
    assert!(f.run(f.ops(26)).is_err());

    let mut f = GrantFixture::new(Shape::Guarded);
    f.view = json!({"branch":0,"cut":f.h.pins[0],"policy":0,"pad":"a".repeat(1300)});
    f.answer = json!({"Answer":{"View":f.view}});
    assert!(f.run(f.ops(26)).is_err());
}

#[test]
fn withheld_members_are_only_accepted_for_enabled_new_calls() {
    let config = cfg([7; 16]);
    let zero_lengths = vec![0u16; WIDTH];
    let slice_call = json!({"Slices":[{"slot":0},{"lengths":zero_lengths,"stamp":"x","data":""}]});
    let grant_call = json!({"Grant":[{"slot":0},0,0,10]});
    let exchange = |call: &Value| Exchange {
        start_ns: 1,
        finish_ns: 2,
        request: json!({"config":config,"member":2,"term":2,"call":call}).to_string(),
        response: None,
        vote: None,
        probing: None,
        cut: None,
    };
    let slices = exchange(&slice_call);
    let grants = exchange(&grant_call);
    assert!(super::super::super::parse(&slices, &config).is_err());
    assert!(
        super::super::super::parse_wire(&slices, &config, true, false)
            .unwrap()
            .reply
            .is_null()
    );
    assert!(super::super::super::parse_wire(&slices, &config, false, true).is_err());
    assert!(super::super::super::parse(&grants, &config).is_err());
    assert!(
        super::super::super::parse_wire(&grants, &config, false, true)
            .unwrap()
            .reply
            .is_null()
    );
    assert!(super::super::super::parse_wire(&grants, &config, true, false).is_err());
}

struct Builder<'a> {
    config: &'a Value,
    trace: Vec<Exchange>,
    at: u64,
}

impl Builder<'_> {
    fn push(
        &mut self,
        member: usize,
        call: Value,
        reply: Option<Value>,
        vote: bool,
        probing: Option<Value>,
        cut: Option<Value>,
    ) {
        let start = self.at;
        let end = start + 10;
        self.at = end + 1;
        let vote = vote.then(|| order::VoteTimes {
            validation: [start + 1, start + 2],
            prepared: start + 3,
            ledger: [start + 4, start + 5],
            draft: Some([start + 6, start + 7]),
        });
        let request =
            json!({"config":self.config,"member":member,"term":2,"call":call}).to_string();
        let response = reply.map(|value| {
            json!({"member":member,"config":self.config,"term":2,"value":{"Ok":value}}).to_string()
        });
        self.trace.push(Exchange {
            start_ns: start,
            finish_ns: end,
            request,
            response,
            vote,
            probing,
            cut,
        });
    }
}

fn stored(config: &Value, member: usize, head: &Value, owners: &Value) -> Value {
    json!({"config":config,"member":member,"term":2,"head":head,"accepted":null,
        "volumes":owners})
}

#[test]
fn layout_flags_replace_only_the_intended_calls_and_legacy_rejects_them() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let (h, sample, trace, config) = one_step(Layout::default(), shape);
        let mut volumes = [None, None];
        audit_layout(
            &trace,
            &sample,
            &h,
            &config,
            &mut volumes,
            Layout::default(),
        )
        .unwrap();
        let mut volumes = [None, None];
        crate::order_check::wire::waves::audit(&trace, &sample, &h, &config, &mut volumes).unwrap();

        let slices_mode = Layout {
            slices: true,
            ..Layout::default()
        };
        let (h, sample, trace, config) = one_step(slices_mode, shape);
        let mut volumes = [None, None];
        audit_layout(&trace, &sample, &h, &config, &mut volumes, slices_mode).unwrap();
        let mut volumes = [None, None];
        assert!(
            crate::order_check::wire::waves::audit(&trace, &sample, &h, &config, &mut volumes)
                .is_err()
        );

        let grant_mode = Layout {
            grant: true,
            ..Layout::default()
        };
        let (h, sample, trace, config) = one_step(grant_mode, shape);
        let mut volumes = [None, None];
        audit_layout(&trace, &sample, &h, &config, &mut volumes, grant_mode).unwrap();
        let mut volumes = [None, None];
        assert!(
            crate::order_check::wire::waves::audit(&trace, &sample, &h, &config, &mut volumes)
                .is_err()
        );

        let both = Layout {
            pending: false,
            slices: true,
            grant: true,
        };
        let (h, sample, trace, config) = one_step(both, shape);
        let mut volumes = [None, None];
        audit_layout(&trace, &sample, &h, &config, &mut volumes, both).unwrap();
        let mut volumes = [None, None];
        assert!(audit_layout(&trace, &sample, &h, &config, &mut volumes, slices_mode).is_err());
        let mut volumes = [None, None];
        assert!(audit_layout(&trace, &sample, &h, &config, &mut volumes, grant_mode).is_err());
        let mut volumes = [None, None];
        assert!(
            crate::order_check::wire::waves::audit(&trace, &sample, &h, &config, &mut volumes)
                .is_err()
        );
    }
}
