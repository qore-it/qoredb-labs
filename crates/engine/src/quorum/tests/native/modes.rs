use super::support::*;
use super::*;

#[test]
fn all_five_native_policies_serve_exact_answers() {
    for policy in [
        indexed::native::Policy::Scan,
        indexed::native::Policy::Eight,
        indexed::native::Policy::Twelve,
        indexed::native::Policy::Sixteen,
        indexed::native::Policy::Adaptive,
    ] {
        fixture(|cfg, net, _| {
            setup(&net, policy);
            let net = TestNet { mask: 3, ..net };
            let mut l = Leader::elect(cfg, 1, net.clone()).unwrap();
            let v0 = view_of(&l);
            let g1 = window(&l, [100, 101, 102, 103, 104, 105, 106, 107], 10, 0);
            let b1 = publish_checked(&mut l, &g1, 1);
            let mut o = Oracle::new();
            o.apply_outcomes(0, &g1, &b1.outcomes);
            flush(&net);
            let v8 = view_of(&l);
            for text in ["alpha", "beta", "gamma", "absent", "alpha beta"] {
                let q = query(text, 0, 40);
                let page = rank_routed(&l, &net, 0, v8.clone(), q.clone(), 64);
                o.assert_hits(&page, &q);
            }
            assert_eq!(
                point(&l, 0, v8.clone(), 10, Select::Latest).unwrap(),
                o.expected_point(10, Select::Latest)
            );
            let Answer::Feed(feed) = l.read(0, Read::Follow(v0, v8, 8)).unwrap() else {
                panic!("follow")
            };
            assert_eq!(feed.items, o.expected_feed(0, 8));
        });
    }
}
