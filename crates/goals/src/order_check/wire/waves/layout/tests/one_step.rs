use super::*;
use order::wave::Mark;

pub(super) fn one_step(
    mode: Layout,
    shape: Shape,
) -> (history::waves::Expected, Sample, Vec<Exchange>, Value) {
    let domain = [9; 16];
    let config = cfg(domain);
    let h = history::waves::expected(domain, shape).unwrap();
    let owners = json!([
        [
            10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10, 10
        ],
        [
            11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11, 11
        ]
    ]);
    let run = &h.runs[0];
    let vote_bytes = 100u64;
    let zero_cut = || json!({"resolved":0,"bound_bytes":0,"checked_frames":0,"checked_bytes":0});
    let probe = |check: Value| json!({"probes":0,"check":check});
    let mut b = Builder {
        config: &config,
        trace: vec![],
        at: 0,
    };
    let call = if mode.slices {
        slices(run).unwrap().0
    } else {
        json!({"Offer":[run.parent,"InlineSeal",run.inputs]})
    };
    let probes = run.plan["work"]["probes"].as_u64().unwrap();
    for member in 0..3 {
        let reply = (member < 2).then(|| {
            json!({"Offered":[stored(&config, member, &run.parent, &owners),
                h.offers[0], run.plan["work"]]})
        });
        b.push(
            member,
            call.clone(),
            reply,
            false,
            (member < 2).then(|| json!({"probes":probes,"check":null})),
            (member < 2).then(zero_cut),
        );
    }
    let launched = b.at;
    let cost = json!({"bindings":WIDTH,"changed":0,"positions":0,"rereads":0,"reused":true,
        "touched":0,"writes":0});
    for member in 0..2 {
        b.push(
            member,
            json!({"Publish":[run.parent,h.offers[0]]}),
            Some(json!({"Certified":[run.tip,run.plan]})),
            true,
            Some(probe(cost.clone())),
            Some(
                json!({"resolved":0,"bound_bytes":vote_bytes,"checked_frames":0,"checked_bytes":0}),
            ),
        );
    }
    for member in 0..2 {
        b.push(
            member,
            json!({"LearnRun":[run.tip,[0,1]]}),
            Some(json!({"Closed":[run.tip,run.receipts]})),
            false,
            Some(probe(Value::Null)),
            Some(
                json!({"resolved":0,"bound_bytes":0,"checked_frames":1,"checked_bytes":vote_bytes}),
            ),
        );
    }
    let ack = b.at;
    let upper = json!({"branch":0,"cut":h.pins[WIDTH],"policy":0});
    if mode.grant {
        let nonce = first_nonce(shape);
        let grant = json!({"Grant":[run.tip,0,0,nonce]});
        for member in 0..3 {
            let reply = (member < 2).then(
                || json!({"Granted":[stored(&config, member, &run.tip, &owners),0,nonce,upper]}),
            );
            b.push(
                member,
                grant.clone(),
                reply,
                false,
                (member < 2).then(|| probe(Value::Null)),
                (member < 2).then(zero_cut),
            );
        }
    } else {
        for member in 0..3 {
            let reply = (member < 2)
                .then(|| json!({"Status":[stored(&config, member, &run.tip, &owners),0]}));
            b.push(
                member,
                json!("Inspect"),
                reply,
                false,
                (member < 2).then(|| probe(Value::Null)),
                (member < 2).then(zero_cut),
            );
        }
        b.push(
            0,
            json!({"Read":[run.tip,0,{"View":[0,null]}]}),
            Some(json!({"Answer":{"View":upper}})),
            false,
            Some(probe(Value::Null)),
            Some(zero_cut()),
        );
    }
    for member in 0..3 {
        let reply =
            (member < 2).then(|| json!({"Status":[stored(&config, member, &run.tip, &owners),0]}));
        b.push(
            member,
            json!("Inspect"),
            reply,
            false,
            (member < 2).then(|| probe(Value::Null)),
            (member < 2).then(zero_cut),
        );
    }
    let lower = json!({"branch":0,"cut":h.pins[0],"policy":0});
    let page = json!({"view":upper,"query":null,"items":h.pages[0],"next":null});
    b.push(
        0,
        json!({"Read":[run.tip,0,{"Follow":[lower,upper,WIDTH]}]}),
        Some(json!({"Answer":{"Feed":page}})),
        false,
        Some(probe(Value::Null)),
        Some(zero_cut()),
    );
    let read_ns = b.at + 10;
    let end_ns = read_ns + 1;
    let drained_ns = end_ns + 1;
    let decisions = run.plan["outcomes"].clone();
    let tip = run.tip["digest"].as_str().unwrap().to_owned();
    let step = Step {
        inputs_ns: 0,
        launched_ns: launched,
        release_ns: launched,
        ack_ns: ack,
        read_ns,
        flushed_ns: read_ns,
        end_ns,
        tip,
        decisions,
        delivered: h.delivered[0].clone(),
        members: std::array::from_fn(|i| Mark {
            member: i as u8,
            ledger_sequence: 4,
            vote_bytes,
            installed: 8,
            pending: 0,
            proof_through: 0,
            carried: 8,
            folds: 0,
            seals: 0,
            open_handles: 1,
            retired: 0,
            retire_ns: 1,
        }),
    };
    let mut sample = minimal_sample(shape);
    sample.start_ns = 0;
    sample.steps = vec![step];
    sample.abandoned_ns = drained_ns;
    sample.drained_ns = drained_ns;
    sample.reopen_ns = 1;
    sample.cuts = h.cuts[..=WIDTH].to_vec();
    sample.recovered = sample.cuts.clone();
    sample.views_sha256 = h.views_sha256.clone();
    sample.reopened_views_sha256 = h.views_sha256.clone();
    (h, sample, b.trace, config)
}
