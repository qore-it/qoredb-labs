use super::super::{Counts, probe};
use super::fixture;
use crate::canonical::{digest_of, is_sha256};
use serde_json::json;
use std::collections::BTreeSet;

#[test]
fn counts_are_per_window_distinct_and_probe_is_deterministic() {
    let (inputs, docs) = fixture::fixture();
    let (counts, value) = probe(&inputs, &docs).expect("probe");
    assert_eq!(counts.len(), 10);
    for (index, window) in docs.iter().enumerate() {
        let mut vocabulary = BTreeSet::new();
        let mut postings = 0u64;
        let mut literals = 0u64;
        for document in window {
            let unique: BTreeSet<String> = document
                .text
                .split_ascii_whitespace()
                .map(|word| word.to_ascii_lowercase())
                .collect();
            postings += u64::try_from(unique.len()).expect("bounded");
            for term in unique {
                if vocabulary.insert(term.clone()) {
                    literals += u64::try_from(term.len()).expect("bounded");
                }
            }
        }
        assert_eq!(
            counts[index],
            Counts {
                postings,
                vocabulary: u64::try_from(vocabulary.len()).expect("bounded"),
                literals,
            }
        );
        assert!(counts[index].postings > 0);
        assert!(counts[index].postings <= 30 * u64::try_from(window.len()).expect("bounded"));
    }
    assert_eq!(value["qualification_evidence"], json!(false));
    assert_eq!(value["windows"], json!(10));
    let shapes = value["shapes"].as_array().expect("shape reports");
    assert_eq!(shapes.len(), 4);
    for shape in shapes {
        assert!(is_sha256(
            shape["documents_sha256"].as_str().expect("doc digest")
        ));
        assert!(is_sha256(
            shape["trace_sha256"].as_str().expect("trace digest")
        ));
        let controls = &shape["controls"];
        assert_eq!(controls["missing_posting_detected"], json!(true));
        assert_eq!(controls["corrupted_coverage_detected"], json!(true));
        assert_eq!(controls["lost_coverage_detected"], json!(true));
        assert_eq!(controls["stale_suffix_matched"], json!(true));
        assert_eq!(controls["missing_authority_unavailable"], json!(true));
        assert_eq!(controls["missing_coverage_fallback"], json!(true));
        assert!(controls["without_fallback_mismatches"].as_u64().unwrap() > 0);
        assert!(
            controls["stale_suffix_without_scan_mismatches"]
                .as_u64()
                .unwrap()
                > 0
        );
        assert!(controls["withheld_representatives"].as_u64().unwrap() > 0);
        assert!(controls["denied_representatives"].as_u64().unwrap() > 0);
        assert!(controls["denied_bytes_not_read"].as_u64().unwrap() > 0);
        assert_eq!(controls["unavailable_dictionary_fallbacks"], json!(1));
    }
    let meter = &value["totals"]["meter"];
    assert!(meter["queries"].as_u64().unwrap() > 0);
    assert!(meter["oracle_matches"].as_u64().unwrap() > 0);
    assert!(meter["queries"].as_u64().unwrap() >= meter["oracle_matches"].as_u64().unwrap());
    assert!(meter["fallback_answers"].as_u64().unwrap() > 0);
    assert!(meter["suffix_answers"].as_u64().unwrap() > 0);
    assert!(meter["suffix_positions"].as_u64().unwrap() > 0);
    assert!(meter["refused_representatives"].as_u64().unwrap() > 0);
    assert!(meter["denied_refusals"].as_u64().unwrap() > 0);
    assert!(meter["withheld_refusals"].as_u64().unwrap() > 0);
    assert!(meter["unavailable_dictionary"].as_u64().unwrap() > 0);
    assert!(meter["corrupted_coverage"].as_u64().unwrap() > 0);
    assert!(meter["missing_coverage"].as_u64().unwrap() > 0);
    assert!(meter["missing_authority"].as_u64().unwrap() > 0);
    assert!(
        meter["control_without_fallback_mismatches"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(
        meter["control_stale_suffix_without_scan_mismatches"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(meter["mismatches"], json!(0));
    assert!(
        value["totals"]["counted_text_bytes_examined"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(is_sha256(
        value["counts_sha256"].as_str().expect("counts digest")
    ));
    assert!(is_sha256(
        value["inputs_sha256"].as_str().expect("inputs digest")
    ));
    assert!(is_sha256(
        value["documents_sha256"].as_str().expect("docs digest")
    ));
    assert!(is_sha256(
        value["traces_sha256"].as_str().expect("trace digest")
    ));
    let (counts_again, value_again) = probe(&inputs, &docs).expect("probe repeat");
    assert_eq!(counts, counts_again);
    assert_eq!(value, value_again);
    assert_eq!(
        value["counts_sha256"],
        json!(digest_of(&counts).expect("counts digest"))
    );
}

#[test]
fn altered_inputs_are_rejected() {
    let (inputs, docs) = fixture::fixture();
    let mut wrong_shape = inputs.clone();
    wrong_shape.windows[0].shape = "Reply".into();
    assert!(matches!(
        probe(&wrong_shape, &docs),
        Err(crate::GoalError::Invalid(_))
    ));
    let mut short_window = docs.clone();
    short_window[4].pop();
    assert!(matches!(
        probe(&inputs, &short_window),
        Err(crate::GoalError::Invalid(_))
    ));
    let mut duplicate_key = docs.clone();
    duplicate_key[0][1].key = duplicate_key[0][0].key;
    assert!(matches!(
        probe(&inputs, &duplicate_key),
        Err(crate::GoalError::Invalid(_))
    ));
    let mut bad_text = docs.clone();
    bad_text[0][0].text = "!".repeat(472);
    assert!(matches!(
        probe(&inputs, &bad_text),
        Err(crate::GoalError::Invalid(_))
    ));
    let mut bad_position = docs.clone();
    bad_position[0][0].position = 0;
    assert!(matches!(
        probe(&inputs, &bad_position),
        Err(crate::GoalError::Invalid(_))
    ));
}
