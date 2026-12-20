use super::*;
use std::collections::BTreeSet;

fn doc(key: u8, transaction: u64, ordinal: u16, text: &str) -> Doc {
    Doc {
        key,
        transaction,
        ordinal,
        text: text.to_owned(),
    }
}

fn syntax_terms(query: &str) -> BTreeSet<String> {
    query
        .split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect()
}

fn recompute(docs: &[Doc], query: &str, coefficient: u64) -> Value {
    let terms = syntax_terms(query);
    let rows: Vec<(&Doc, Vec<String>)> =
        docs.iter().map(|doc| (doc, tokenize(&doc.text))).collect();
    let n = rows.len() as u64;
    let total = rows
        .iter()
        .map(|(_, tokens)| tokens.len() as u64)
        .sum::<u64>();
    let mut matches = Vec::new();
    for (doc, tokens) in &rows {
        let found: BTreeSet<&String> = tokens.iter().filter(|t| terms.contains(*t)).collect();
        if found.len() != terms.len() || !(START..END).contains(&doc.key) {
            continue;
        }
        let freq = tokens.iter().filter(|t| terms.contains(*t)).count() as u64;
        let numerator = coefficient * freq * total;
        let denominator = numerator + total + 3 * (tokens.len() as u64) * n;
        matches.push((*doc, numerator, denominator));
    }
    matches.sort_by(|a, b| {
        (u128::from(b.1) * u128::from(a.2))
            .cmp(&(u128::from(a.1) * u128::from(b.2)))
            .then_with(|| {
                (a.0.key, a.0.transaction, a.0.ordinal).cmp(&(
                    b.0.key,
                    b.0.transaction,
                    b.0.ordinal,
                ))
            })
    });
    matches.truncate(LIMIT);
    Value::Array(
        matches
            .into_iter()
            .map(|(doc, numerator, denominator)| {
                json!([
                    doc.key,
                    doc.transaction,
                    doc.ordinal,
                    numerator,
                    denominator,
                    sha256_hex(doc.text.as_bytes()),
                ])
            })
            .collect(),
    )
}

fn hit_ids(cut: &Value, probe: usize) -> Vec<(u64, u64, u64)> {
    cut[probe]
        .as_array()
        .expect("probe page")
        .iter()
        .map(|row| {
            (
                row[0].as_u64().expect("key"),
                row[1].as_u64().expect("transaction"),
                row[2].as_u64().expect("ordinal"),
            )
        })
        .collect()
}

fn counts_for(shape: order::wave::Shape) -> Vec<usize> {
    match shape {
        order::wave::Shape::Guarded => vec![32, 52, 72],
        order::wave::Shape::Reply => vec![32, 64, 96],
        _ => panic!("unexpected wave shape"),
    }
}

fn check_cuts(shape: order::wave::Shape) -> Value {
    let value = expected(shape).unwrap();
    let history = waves::expected(DOMAIN, shape).unwrap();
    let payload = order::payload(0, 0, 472);
    let positive = payload.split_ascii_whitespace().next().unwrap();
    let probes = [positive, "absent-d070"];
    let cuts = value.as_array().expect("cuts");
    assert_eq!(cuts.len(), CUTS.len());
    let mut counts = Vec::new();
    for (index, &through) in CUTS.iter().enumerate() {
        let page = cuts[index].as_array().expect("cut probes");
        assert_eq!(page.len(), 2);
        let docs = latest_docs(&history, through).unwrap();
        counts.push(docs.len());
        for (probe, text) in probes.iter().enumerate() {
            assert_eq!(page[probe], recompute(&docs, text, 4));
        }
        assert!(page[1].as_array().unwrap().is_empty());
        for row in page[0].as_array().expect("positive hits") {
            assert_eq!(row.as_array().expect("tuple").len(), 6);
            assert!(row[3].as_u64().unwrap() > 0);
            assert!(row[4].as_u64().unwrap() > row[3].as_u64().unwrap());
            assert_eq!(row[5].as_str().unwrap().len(), 64);
        }
    }
    assert_eq!(counts, counts_for(shape));
    value
}

#[test]
fn oracle_matches_history_and_keeps_guard_and_reply_differences() {
    let guarded = check_cuts(order::wave::Shape::Guarded);
    let reply = check_cuts(order::wave::Shape::Reply);
    assert_eq!(
        (0..3)
            .map(|cut| hit_ids(&guarded[cut], 0))
            .collect::<Vec<_>>(),
        vec![vec![(0, 1, 0)], vec![(0, 1, 0)], vec![(0, 1, 0)]]
    );
    assert_eq!(
        (0..3)
            .map(|cut| hit_ids(&reply[cut], 0))
            .collect::<Vec<_>>(),
        vec![
            vec![(0, 1, 0)],
            vec![(0, 1, 0), (16, 9, 0)],
            vec![(0, 1, 0), (16, 9, 0), (32, 17, 0)],
        ]
    );
    let history = waves::expected(DOMAIN, order::wave::Shape::Guarded).unwrap();
    let docs = latest_docs(&history, 24).unwrap();
    assert!(docs.iter().all(|doc| doc.key != 16));
    let history = waves::expected(DOMAIN, order::wave::Shape::Reply).unwrap();
    let docs = latest_docs(&history, 24).unwrap();
    let copied = order::payload(0, 0, 472);
    for key in [16u8, 32] {
        let doc = docs.iter().find(|doc| doc.key == key).unwrap();
        assert_eq!(doc.text, copied);
    }
}

#[test]
fn oracle_rejects_mutated_results_and_score_drift() {
    let docs = vec![
        doc(5, 1, 0, "Alpha Beta Gamma"),
        doc(2, 1, 1, "alpha alpha delta"),
        doc(9, 2, 0, "beta gamma delta"),
    ];
    let hits = search(&docs, "ALPHA").unwrap();
    let good = tuples(&hits);
    assert_eq!(good, recompute(&docs, "ALPHA", 4));
    assert_eq!(good[0][0], json!(2));
    assert_eq!(good[0][3], json!(72));
    assert_eq!(good[0][4], json!(108));
    assert_eq!(good[1][0], json!(5));
    assert_eq!(good[1][3], json!(36));
    assert_eq!(good[1][4], json!(72));

    fn mutated(docs: &[Doc], good: &Value, f: impl FnOnce(&mut Value)) {
        let mut copy = good.clone();
        f(&mut copy);
        assert!(copy != *good);
        assert!(copy != recompute(docs, "ALPHA", 4));
    }
    fn set(field: usize, value: Value) -> impl FnOnce(&mut Value) {
        move |v: &mut Value| {
            v.as_array_mut().unwrap()[0].as_array_mut().unwrap()[field] = value;
        }
    }
    mutated(&docs, &good, set(0, json!(3)));
    mutated(&docs, &good, set(1, json!(2)));
    mutated(&docs, &good, set(2, json!(2)));
    mutated(&docs, &good, set(3, json!(81)));
    mutated(&docs, &good, set(4, json!(127)));
    mutated(&docs, &good, set(5, json!("0".repeat(64))));
    mutated(&docs, &good, |v| v.as_array_mut().unwrap().swap(0, 1));
}

#[test]
fn drifted_scores_and_mutated_documents_differ_from_the_oracle() {
    let docs = vec![
        doc(5, 1, 0, "Alpha Beta Gamma"),
        doc(2, 1, 1, "alpha alpha delta"),
        doc(9, 2, 0, "beta gamma delta"),
    ];
    let good = tuples(&search(&docs, "ALPHA").unwrap());
    assert_eq!(good, recompute(&docs, "ALPHA", 4));
    assert_ne!(recompute(&docs, "ALPHA", 5), good);

    let mut mutated_docs = docs.clone();
    mutated_docs[1].text = "alpha beta delta".into();
    let mutated = tuples(&search(&mutated_docs, "ALPHA").unwrap());
    assert_ne!(mutated, good);
    assert_eq!(mutated, recompute(&mutated_docs, "ALPHA", 4));
    assert_ne!(recompute(&mutated_docs, "ALPHA", 5), mutated);

    let positive = order::payload(0, 0, 472);
    let positive = positive.split_ascii_whitespace().next().unwrap();

    let history = waves::expected(DOMAIN, order::wave::Shape::Reply).unwrap();
    let original = latest_docs(&history, 24).unwrap();
    let before = tuples(&search(&original, positive).unwrap());
    let mut changed = original.clone();
    for doc in &mut changed {
        if doc.key == 16 {
            doc.text = order::payload(8, 16, 472);
        }
    }
    let after = tuples(&search(&changed, positive).unwrap());
    assert_ne!(before, after);
    assert_eq!(after, recompute(&changed, positive, 4));

    let history = waves::expected(DOMAIN, order::wave::Shape::Guarded).unwrap();
    let original = latest_docs(&history, 24).unwrap();
    let before = tuples(&search(&original, positive).unwrap());
    let mut changed = original.clone();
    for doc in &mut changed {
        if doc.key == 22 {
            doc.text = order::payload(0, 0, 472);
        }
    }
    let after = tuples(&search(&changed, positive).unwrap());
    assert_ne!(before, after);
    assert_eq!(after, recompute(&changed, positive, 4));
}
