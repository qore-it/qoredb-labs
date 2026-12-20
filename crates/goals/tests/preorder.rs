//! Do the generated messages suffice when the receiver, not the owners, learns order?
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::{certification::*, exchange::compile, synthesize},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn oracle(shape: Shape, base: [u8; 4], order: Order) -> Decisions {
    let mut events: Vec<_> = base
        .into_iter()
        .enumerate()
        .filter(|(_, s)| *s != 0)
        .map(|(k, s)| (k, if s == 1 { 5 } else { 9 }))
        .collect();
    let mut verdicts = [0; 4];
    for (position, t) in order.into_iter().enumerate() {
        let (range, upper, target, unique) = match shape {
            Shape::Independent => (0..0, 0, usize::from(t), true),
            Shape::Hot => (0..0, 0, 0, true),
            Shape::Cross => [
                (1..3, 5, 0, true),
                (0..1, 9, 3, true),
                (3..4, 9, 1, false),
                (1..2, 9, 2, false),
            ][usize::from(t)]
            .clone(),
        };
        if events
            .iter()
            .any(|(k, time)| range.contains(k) && *time <= upper)
        {
            verdicts[position] = 2;
        } else if unique && events.iter().any(|(k, _)| *k == target) {
            verdicts[position] = 1;
        } else {
            events.push((target, 5));
        }
    }
    verdicts
}

fn bits(symbols: [usize; 2]) -> u32 {
    symbols
        .map(|n| usize::BITS - (n - 1).leading_zeros())
        .into_iter()
        .sum()
}

fn number(v: Decisions) -> u32 {
    u32::from_be_bytes(v)
}

fn study(shape: Shape, split: [u8; 2]) -> Value {
    let any = generate(shape, split).unwrap();
    let full = orders()
        .into_iter()
        .map(|o| {
            states()
                .map(|x| {
                    states()
                        .map(|y| oracle(shape, join(split, x, y).unwrap(), o))
                        .collect()
                })
                .collect()
        })
        .collect::<Vec<_>>();
    let minimum = compile(&full).unwrap();
    assert_eq!(any.symbols(), minimum.symbols());
    let mut worlds = vec![];
    let mut readings = vec![];
    let mut failed_orders = 0;
    let mut late = BTreeMap::<u32, usize>::new();
    let mut example = None;
    let mut mismatches = 0;
    let mut messages = BTreeSet::new();
    for (k, o) in orders().into_iter().enumerate() {
        let fixed = ordered(shape, split, o).unwrap();
        *late.entry(bits(fixed.symbols())).or_default() += 1;
        let mut projections = BTreeMap::new();
        let mut ambiguous = false;
        for x in states() {
            for y in states() {
                let local = join(split, x, y).unwrap();
                let result = oracle(shape, local, o);
                let left = any.left(x).unwrap();
                let right = any.right(y).unwrap();
                assert_eq!(any.resolve(left, right, o), Some(result));
                let a = fixed.left(x).unwrap();
                let b = fixed.right(y).unwrap();
                assert_eq!(fixed.resolve(a, b, o), Some(result));
                messages.insert((left.symbol(), right.symbol(), o));
                let u = participant(shape, split, x, false, o).unwrap();
                let v = participant(shape, split, y, true, o).unwrap();
                let vote = std::array::from_fn(|n| u[n].max(v[n]));
                mismatches += usize::from(vote != result);
                if let Some((other, old)) = projections.insert((u, v), (local, result))
                    && old != result
                {
                    ambiguous = true;
                    example.get_or_insert_with(||json!({
                        "order":o,"local_verdicts":[u,v],"states":[other,local],"required":[old,result]
                    }));
                }
                let id = format!("w{}", worlds.len());
                worlds.push(
                    json!({"id":id,"context":format!("schedule-{k}"),"required":number(result)}),
                );
                let mut values = vec![
                    number(u),
                    number(v),
                    left.symbol() as u32,
                    right.symbol() as u32,
                ];
                for s in local {
                    values.extend([u32::from(s != 0), u32::from(s == 1)]);
                }
                readings.push(json!({"id":id,"values":values}));
            }
        }
        failed_orders += usize::from(ambiguous);
    }
    assert_eq!(messages.len(), minimum.decoder_entries());
    let target = serde_json::to_vec(&json!({
        "schema":"qoredb-goals/target/v1","loss_budget":0,
        "task":{"task":"qoredb.multi-pb","failure_family":"order-independent-validation"},
        "worlds":worlds
    }))
    .unwrap();
    let input = serde_json::to_vec(&json!({
        "schema":"qoredb-goals/channels/v1","target_sha256":sha256_hex(&target),
        "channels":["votes-a","votes-b","compiled-a","compiled-b","latest126","at5-126",
            "latest127","at5-127","latest128","at5-128","latest129","at5-129"],
        "controls":[{"name":"local","channels":["votes-a","votes-b"]},
            {"name":"generated","channels":["compiled-a","compiled-b"]},
            {"name":"latest","channels":["latest126","latest127","latest128","latest129"]}],
        "readings":readings
    }))
    .unwrap();
    let proof = synthesize(&target, &input).unwrap();
    assert_eq!(proof.worlds, 1944);
    assert_eq!(
        proof.controls[0].counterexample.is_some(),
        failed_orders != 0
    );
    assert!(proof.controls[1].counterexample.is_none());
    let mut missing: Value = serde_json::from_slice(&target).unwrap();
    missing["loss_budget"] = json!(1);
    let missing = serde_json::to_vec(&missing).unwrap();
    let mut rebound: Value = serde_json::from_slice(&input).unwrap();
    rebound["target_sha256"] = json!(sha256_hex(&missing));
    let loss = synthesize(&missing, &serde_json::to_vec(&rebound).unwrap()).unwrap();
    let failure = loss.controls[1]
        .counterexample
        .as_ref()
        .expect("an uncopied symbol can disappear");
    assert_eq!(failure.lost.len(), 1);
    assert_eq!(
        proof.controls[2].counterexample.is_some(),
        shape == Shape::Cross
    );
    let predicates = proof
        .minimal_sets
        .iter()
        .filter(|s| {
            s.iter()
                .all(|k| k.starts_with("latest") || k.starts_with("at5-"))
        })
        .collect::<Vec<_>>();
    assert!(!predicates.is_empty());
    json!({"shape":format!("{shape:?}"),"left":split,"worlds":proof.worlds,"symbols":any.symbols(),
        "bits":bits(any.symbols()),"transitions":any.decoder_entries(),"unrolled":minimum.decoder_entries(),
        "ordered_bits_histogram":late,
        "unmergeable_orders":failed_orders,"max_veto_errors":mismatches,"example":example,
        "minimal_predicate_controls":predicates,"minimal_sets":proof.minimal_sets.len(),
        "loss_witness":failure,"target_sha256":proof.target_sha256,"channels_sha256":proof.inventory_sha256})
}

#[test]
fn synthesize_and_challenge_the_same_request_set_under_every_owner_split() {
    let mut cases = 0;
    for shape in SHAPES {
        for split in SPLITS {
            let report = study(shape, split);
            if shape == Shape::Cross {
                assert_ne!(report["unmergeable_orders"], 0);
                assert!(report["example"].is_object());
            } else {
                assert_eq!(report["unmergeable_orders"], 0);
                assert_eq!(report["max_veto_errors"], 0);
            }
            cases += report["worlds"].as_u64().unwrap();
            println!("preorder {report}");
        }
    }
    assert_eq!(cases, 17496);
}

#[test]
fn distinct_global_decisions_despite_the_same_two_local_executions() {
    let split = [126, 129];
    let order = [0, 1, 2, 3];
    let p = generate(Shape::Cross, split).unwrap();
    let a = p.left([0, 0]).unwrap();
    let b = p.right([0, 1]).unwrap();
    let c = p.right([1, 0]).unwrap();
    assert_eq!(
        participant(Shape::Cross, split, [0, 1], true, order),
        participant(Shape::Cross, split, [1, 0], true, order)
    );
    assert_ne!(b.symbol(), c.symbol());
    assert_eq!(p.resolve(a, b, order), Some([2, 0, 2, 0]));
    assert_eq!(p.resolve(a, c, order), Some([2, 0, 2, 2]));
    // The table cannot repair an unreported intervening change.
    let stale = p.right([0, 0]).unwrap();
    assert_ne!(p.resolve(a, stale, order), p.resolve(a, c, order));
}

#[test]
fn find_short_expressions_for_the_generated_owner_classes() {
    let p = generate(Shape::Cross, [126, 129]).unwrap();
    let columns = ["has127", "at127", "has128", "at128"];
    let mut features = columns.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    for (i, a) in columns.iter().enumerate() {
        for b in &columns[i + 1..] {
            features.push(format!("{a}-or-{b}"));
        }
    }
    let mut worlds = vec![];
    let mut readings = vec![];
    for [x, y] in states() {
        let id = format!("s{x}{y}");
        let required = p.right([x, y]).unwrap().symbol();
        worlds.push(json!({"id":id,"context":"owner","required":required}));
        let atoms = [x != 0, x == 1, y != 0, y == 1];
        let mut values = atoms.map(u8::from).to_vec();
        for (i, a) in atoms.iter().enumerate() {
            for b in &atoms[i + 1..] {
                values.push(u8::from(a | b));
            }
        }
        readings.push(json!({"id":id,"values":values}));
    }
    let target = serde_json::to_vec(&json!({"schema":"qoredb-goals/target/v1",
        "task":{"task":"qoredb.multi-pb","failure_family":"order-independent-validation"},
        "loss_budget":0,"worlds":worlds}))
    .unwrap();
    let input = serde_json::to_vec(&json!({"schema":"qoredb-goals/channels/v1",
        "target_sha256":sha256_hex(&target),"channels":features,"readings":readings,
        "controls":[{"name":"per-key","channels":columns}]}))
    .unwrap();
    let report = synthesize(&target, &input).unwrap();
    let shortest = report
        .minimal_sets
        .iter()
        .filter(|s| s.len() == 2)
        .collect::<Vec<_>>();
    assert!(shortest.iter().any(|s| **s == ["has127", "at127-or-at128"]));
    assert!(report.minimal_sets.iter().all(|s| s.len() >= 2));
    println!("expressions {}", json!(shortest));
}

#[test]
fn a_simple_range_predicate_matches_the_best_generated_placement() {
    let shape = Shape::Cross;
    let p = generate(shape, [126, 129]).unwrap();
    let mut left = BTreeMap::new();
    let mut right = BTreeMap::new();
    for [a, b] in states() {
        let x = left
            .entry((a != 0, b != 0))
            .or_insert_with(|| p.left([a, b]).unwrap());
        let y = right
            .entry((a != 0, a == 1 || b == 1))
            .or_insert_with(|| p.right([a, b]).unwrap());
        assert_eq!(x.symbol(), p.left([a, b]).unwrap().symbol());
        assert_eq!(y.symbol(), p.right([a, b]).unwrap().symbol());
    }
    assert_eq!([left.len(), right.len()], p.symbols());
    for [a, d] in states() {
        for [b, c] in states() {
            let l = left[&(a != 0, d != 0)];
            let r = right[&(b != 0, b == 1 || c == 1)];
            for order in orders() {
                assert_eq!(
                    p.resolve(l, r, order),
                    Some(oracle(shape, [a, b, c, d], order))
                );
            }
        }
    }
}
