use super::super::build_shapes;
use super::super::engine::{
    Authority, Doc, DocId, Index, Meter, Outcome, SIDE_POSITIONS, TermMode, oracle, query,
    shortcut_literal, tie_groups, vocab,
};
use super::fixture;
use super::{hit_rows, independent_hits};

#[test]
fn ranking_formula_ties_conjunction_and_identity_are_exact() {
    let authority = Authority::all();
    let docs = vec![
        Doc {
            id: DocId {
                position: 1,
                ordinal: 0,
                key: 2,
            },
            text: "red shared".into(),
            tokens: 2,
        },
        Doc {
            id: DocId {
                position: 2,
                ordinal: 0,
                key: 1,
            },
            text: "red red shared".into(),
            tokens: 3,
        },
        Doc {
            id: DocId {
                position: 1,
                ordinal: 1,
                key: 3,
            },
            text: "red shared".into(),
            tokens: 2,
        },
        Doc {
            id: DocId {
                position: 3,
                ordinal: 1,
                key: 2,
            },
            text: "red shared".into(),
            tokens: 2,
        },
        Doc {
            id: DocId {
                position: 4,
                ordinal: 0,
                key: 0,
            },
            text: "blue".into(),
            tokens: 1,
        },
    ];
    let red = vec!["red".to_string()];
    let mut meter = Meter::default();
    let got = query(
        &docs,
        4,
        None,
        TermMode::Literal,
        &red,
        Some(&authority),
        &mut meter,
    );
    assert_eq!(hit_rows(&got), independent_hits(&docs, 4, &authority, &red));
    let expected = oracle(&docs, 4, &red, Some(&authority));
    assert!(got.same_answer(&expected));
    let hits = got.hits().expect("answered");
    assert!(tie_groups(hits) > 0);
    let first = &hits[0];
    assert_eq!(
        first.id,
        DocId {
            position: 2,
            ordinal: 0,
            key: 1
        }
    );
    assert_eq!(first.freq, 2);
    assert_eq!(first.len, 3);
    let n = 5u64;
    let total = 2u64 + 3 + 2 + 2 + 1;
    let weighted = 4u128 * 2 * u128::from(total);
    let den = weighted + u128::from(total) + 3 * 3 * u128::from(n);
    assert_eq!(first.num, weighted);
    assert_eq!(first.den, den);
    assert_eq!(
        first.ppm,
        u64::try_from(weighted * 1_000_000 / den).unwrap_or(u64::MAX)
    );
    let conjunction = vec!["red".to_string(), "shared".to_string()];
    let both = query(
        &docs,
        4,
        None,
        TermMode::Literal,
        &conjunction,
        Some(&authority),
        &mut Meter::default(),
    );
    assert_eq!(
        hit_rows(&both),
        independent_hits(&docs, 4, &authority, &conjunction)
    );
    assert_eq!(both.hits().expect("conjunction").len(), 4);
    let absent = vec!["missing".to_string()];
    let empty = query(
        &docs,
        4,
        None,
        TermMode::Literal,
        &absent,
        Some(&authority),
        &mut Meter::default(),
    );
    assert!(matches!(empty, Outcome::Answered { .. }));
    assert!(empty.hits().expect("answered").is_empty());
    let none = query(
        &docs,
        4,
        None,
        TermMode::Literal,
        &absent,
        None,
        &mut Meter::default(),
    );
    assert_eq!(none, Outcome::Unavailable("missing authority"));
}

#[test]
fn every_visible_position_in_all_shapes_matches_independent_scan() {
    let (inputs, docs) = fixture::fixture();
    let shapes = build_shapes(&inputs, &docs).expect("shapes");
    let authority = Authority::all();
    for shape in &shapes {
        let vocabulary = vocab(&shape.docs);
        let first = vocabulary.iter().next().cloned().expect("term");
        let second = vocabulary
            .iter()
            .nth(1)
            .cloned()
            .unwrap_or_else(|| first.clone());
        let terms = vec![
            vec!["absentterm0".to_string()],
            vec![first.clone()],
            vec![first, second],
        ];
        for visible in 0..=shape.max_position {
            let eager = Index::build(&shape.docs, visible);
            let previous = visible.saturating_sub(SIDE_POSITIONS);
            let bounded = Index::build(&shape.docs, previous);
            for query_terms in &terms {
                let expected = independent_hits(&shape.docs, visible, &authority, query_terms);
                let expected_outcome = oracle(&shape.docs, visible, query_terms, Some(&authority));
                for (index, mode, bounded_flag) in [
                    (&eager, TermMode::Literal, false),
                    (&eager, TermMode::Borrow, false),
                    (&bounded, TermMode::Literal, true),
                    (&bounded, TermMode::Borrow, true),
                ] {
                    let mut meter = Meter::default();
                    let outcome = query(
                        &shape.docs,
                        visible,
                        Some(index),
                        mode,
                        query_terms,
                        Some(&authority),
                        &mut meter,
                    );
                    assert_eq!(hit_rows(&outcome), expected);
                    assert!(outcome.same_answer(&expected_outcome));
                    assert_eq!(meter.mismatches, 0);
                    if bounded_flag && visible > 0 {
                        match &outcome {
                            Outcome::Answered {
                                via: super::super::engine::Via::SuffixIndexed,
                                ..
                            } => {
                                assert_eq!(meter.suffix_positions, visible - previous);
                                assert!(meter.suffix_answers > 0);
                            }
                            Outcome::Answered {
                                via: super::super::engine::Via::FallbackScan,
                                ..
                            } => {
                                assert!(meter.scan_docs > 0);
                            }
                            other => panic!("unexpected {other:?}"),
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn missing_posting_lost_coverage_and_stale_suffix_fall_back_with_quantified_mismatch() {
    let (inputs, docs) = fixture::fixture();
    let shapes = build_shapes(&inputs, &docs).expect("shapes");
    let shape = shapes.first().expect("shape");
    let visible = shape.max_position;
    let authority = Authority::all();
    let base = Index::build(&shape.docs, visible);
    let term = base.literal.keys().next().cloned().expect("term");
    let expected_outcome = oracle(
        &shape.docs,
        visible,
        std::slice::from_ref(&term),
        Some(&authority),
    );
    let expected = hit_rows(&expected_outcome);

    let mut broken = base.clone();
    let target = broken
        .literal
        .get(&term)
        .and_then(|postings| postings.first())
        .expect("posting")
        .id;
    if let Some(postings) = broken.literal.get_mut(&term) {
        postings.retain(|posting| posting.id != target);
    }
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&broken),
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&authority),
        &mut meter,
    );
    assert_eq!(hit_rows(&outcome), expected);
    assert!(meter.corrupted_coverage > 0);
    assert_ne!(
        shortcut_literal(
            &broken,
            &shape.docs,
            visible,
            std::slice::from_ref(&term),
            Some(&authority),
        )
        .into_iter()
        .map(|hit| (hit.id, hit.key, hit.freq, hit.len, hit.ppm))
        .collect::<Vec<_>>(),
        expected
    );

    let mut stale = base.clone();
    stale.through = visible + 1;
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&stale),
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&authority),
        &mut meter,
    );
    assert_eq!(hit_rows(&outcome), expected);
    assert!(meter.stale_coverage > 0);

    let mut lost = base.clone();
    lost.literal.remove(&term);
    for terms in lost.covered.values_mut() {
        terms.remove(&term);
    }
    lost.coverage_digest = super::super::engine::coverage_digest(lost.through, &lost.covered);
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&lost),
        TermMode::Literal,
        std::slice::from_ref(&term),
        Some(&authority),
        &mut meter,
    );
    assert_eq!(hit_rows(&outcome), expected);
    assert!(meter.corrupted_coverage > 0);
    assert_ne!(
        shortcut_literal(
            &lost,
            &shape.docs,
            visible,
            std::slice::from_ref(&term),
            Some(&authority),
        )
        .into_iter()
        .map(|hit| (hit.id, hit.key, hit.freq, hit.len, hit.ppm))
        .collect::<Vec<_>>(),
        expected
    );

    let previous = visible - SIDE_POSITIONS;
    let side = Index::build(&shape.docs, previous);
    let suffix_term = shape
        .docs
        .iter()
        .filter(|doc| doc.id.position > previous && doc.id.position <= visible)
        .find_map(|doc| {
            doc.text
                .split_ascii_whitespace()
                .next()
                .map(|word| word.to_ascii_lowercase())
        })
        .expect("suffix term");
    let suffix_expected = oracle(
        &shape.docs,
        visible,
        std::slice::from_ref(&suffix_term),
        Some(&authority),
    );
    let mut meter = Meter::default();
    let outcome = query(
        &shape.docs,
        visible,
        Some(&side),
        TermMode::Literal,
        std::slice::from_ref(&suffix_term),
        Some(&authority),
        &mut meter,
    );
    assert!(outcome.same_answer(&suffix_expected));
    assert_eq!(meter.suffix_positions, SIDE_POSITIONS);
    assert!(meter.suffix_answers > 0);
    assert_ne!(
        shortcut_literal(
            &side,
            &shape.docs,
            visible,
            std::slice::from_ref(&suffix_term),
            Some(&authority),
        )
        .into_iter()
        .map(|hit| (hit.id, hit.key, hit.freq, hit.len, hit.ppm))
        .collect::<Vec<_>>(),
        hit_rows(&suffix_expected)
    );
}
