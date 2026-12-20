use super::*;
use crate::quorum::indexed::{record::Body, tests::fixture};

fn offered(first: &str) -> (Anchor, Vec<tx::Input>, Vec<String>) {
    let image = fixture(1, 1);
    let config = image.anchor.config;
    let parent = Anchor {
        config,
        tip: Head::initial(config.domain),
        term: 2,
        last: String::new(),
        bytes: 0,
    };
    let inputs = image
        .bindings
        .iter()
        .enumerate()
        .map(|(i, (_, bytes))| {
            let mut input: tx::Input = serde_json::from_slice(bytes).unwrap();
            if i == 0 {
                input.writes[0].edit = branches::Edit::Put(first.to_owned());
            }
            input
        })
        .collect::<Vec<_>>();
    let addresses = inputs
        .iter()
        .map(|t| service::staged::address(t).unwrap())
        .collect();
    (parent, inputs, addresses)
}

fn bind(body: Body, anchor: &Anchor, addresses: &[String], first: Verdict) -> Bound {
    let mut tip = anchor.tip.clone();
    let mut outcomes = vec![];
    for (i, a) in addresses.iter().enumerate() {
        let verdict = if i == 0 { first } else { Verdict::Committed };
        tip = tip.advance_link(a, verdict).unwrap();
        outcomes.push(Decision {
            verdict,
            receipt: Receipt {
                sequence: tip.slot,
                store_id: anchor.config.domain,
                events: u16::from(verdict == Verdict::Committed),
            },
        });
    }
    let batch = Batch {
        outcomes,
        reused: vec![false; 8],
        work: ValidationWork::default(),
    };
    body.bind(anchor, &batch, &tip).unwrap()
}

#[test]
fn unchanged_inputs_cannot_preselect_the_visible_corpus() {
    let text = "New NEW strasse \u{03bb} \"term\"\tnew";
    let (a, inputs, addresses) = offered(text);
    for policy in [Policy::Scan, Policy::Sixteen, Policy::Adaptive] {
        let mut stamps = vec![];
        for verdict in [Verdict::Committed, Verdict::Conflict] {
            let late = Body::prepare(a.config, &a.tip, &inputs, &addresses, None).unwrap();
            let mut features = Prepared::new(policy);
            let early = Body::prepare_with(
                a.config,
                &a.tip,
                &inputs,
                &addresses,
                None,
                Some(&mut features),
            )
            .unwrap();
            assert_eq!(late.digest, early.digest);
            stamps.push(early.digest.clone());
            let plain = bind(late, &a, &addresses, verdict);
            let streamed = bind(early, &a, &addresses, verdict);
            let (_, base) = construct(&plain, 0, policy, None, None).unwrap();
            let (metadata, live) = construct(&streamed, 0, policy, Some(features), None).unwrap();
            assert_eq!(base.frame, live.frame);
            assert_eq!(base.reparsed_bytes, live.transcript_bytes);
            assert_eq!(live.reparsed_bytes, 0);
            let committed = verdict == Verdict::Committed;
            assert_eq!(
                live.discarded_bytes,
                if committed { 0 } else { text.len() as u64 }
            );
            assert_eq!(live.discarded_tokens, if committed { 0 } else { 6 });
            let q = Query {
                select: Select::Latest,
                start: 0,
                end: 255,
                text: Some("new".into()),
            };
            let r = search(&[(&streamed, &metadata)], 8, &q).unwrap();
            assert_eq!(r.total, usize::from(committed));
            assert_eq!(r.positions.contains(&1), committed);
        }
        assert_eq!(stamps[0], stamps[1]);
    }
}

#[test]
fn stale_partial_or_reordered_features_fail_before_selection() {
    let (a, inputs, addresses) = offered("one");
    let bound = bind(
        Body::prepare(a.config, &a.tip, &inputs, &addresses, None).unwrap(),
        &a,
        &addresses,
        Verdict::Committed,
    );
    for change in 0..4 {
        let (_, staged, keys) = offered(if change == 0 { "two" } else { "one" });
        let mut p = Prepared::new(Policy::Adaptive);
        Body::prepare_with(a.config, &a.tip, &staged, &keys, None, Some(&mut p)).unwrap();
        match change {
            1 => {
                p.parts.pop();
            }
            2 => p.parts.swap(3, 4),
            3 => p.parts[0].lengths.clear(),
            _ => {}
        }
        assert!(matches!(
            construct(&bound, 0, Policy::Adaptive, Some(p), None),
            Err(Failure::Corrupt)
        ));
    }
}

#[test]
fn streaming_body_enforces_the_same_capacity_and_member_binding() {
    let (a, inputs, addresses) = offered("encoded");
    let policy = Policy::Sixteen;
    let mut p = Prepared::new(policy);
    let early =
        Body::prepare_with(a.config, &a.tip, &inputs, &addresses, None, Some(&mut p)).unwrap();
    assert_eq!(p.add(&inputs[0], "overflow"), Err(Failure::Limit));
    let b = bind(early, &a, &addresses, Verdict::Committed);
    let (_, zero) = construct(&b, 0, policy, Some(p), None).unwrap();
    let (_, one) = construct(&b, 1, policy, None, None).unwrap();
    assert_ne!(zero.frame, one.frame);
    assert!(construct(&b, 0, policy, None, Some(&one.frame)).is_err());
}
