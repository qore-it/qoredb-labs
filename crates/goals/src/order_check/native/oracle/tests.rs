use super::*;
use qoredb_goals::canonical::{digest_of, is_sha256};
use qoredb_goals::order::wave::Shape;
use serde_json::json;
use std::collections::BTreeSet;

mod support;
use support::*;

#[test]
fn trailer_schema_and_metadata_agree_for_fixed_and_adaptive_modes() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = trace(shape);
        for mode in [0u8, 8, 12, 16, 255] {
            let out = expected(&h, mode).unwrap();
            check_trailer_schema(&h, &out, mode);
            assert_eq!(out.trailers.len(), 3);
            for trailer in &out.trailers {
                assert!(!trailer.is_empty());
                assert!(parse_trailer(trailer).is_ok());
            }
        }
    }
}

#[test]
fn adaptive_widths_match_exhaustive_cost_packed_and_lexicographic_ties() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = trace(shape);
        let (slots, _) = load(&h).unwrap();
        let out = expected(&h, 255).unwrap();
        for g in 0..3 {
            let (_, groups) = parse_trailer(&out.trailers[g]).unwrap();
            let widths: [u8; WIDTH] = std::array::from_fn(|i| groups[i].0);
            let (_, _, expected) = adaptive_options(&slots[g], ADAPTIVE_CAP);
            assert_eq!(widths, expected, "adaptive widths differ in window {g}");
        }
    }
}

#[test]
fn forced_collisions_indicate_false_candidates_but_never_change_answers() {
    let (first, second) = collision_pair();
    assert_ne!(first, second);
    assert_eq!(high_bits(&first, 8), high_bits(&second, 8));
    assert_ne!(high_bits(&first, 16), high_bits(&second, 16));

    let mut left = BTreeSet::new();
    left.insert(first.clone());
    let mut both = left.clone();
    both.insert(second.clone());
    let mut query = BTreeSet::new();
    query.insert(second.clone());
    let empty = BTreeSet::new();
    let left_refs: Vec<&BTreeSet<String>> = (0..WIDTH)
        .map(|i| if i == 0 { &left } else { &empty })
        .collect();
    let both_refs: Vec<&BTreeSet<String>> = (0..WIDTH)
        .map(|i| if i == 0 { &both } else { &empty })
        .collect();
    let inputs = [1000u64; WIDTH];
    let narrow = filter::build_groups(&left_refs, &inputs, 8).unwrap();
    let wide = filter::build_groups(&left_refs, &inputs, 16).unwrap();
    assert!(narrow[0].indicates(&query));
    assert!(!wide[0].indicates(&query));
    assert_eq!(narrow[0].prefixes.len(), 1);
    assert_eq!(narrow[0].packed, vec![high_bits(&first, 8) as u8]);
    let deduped = filter::build_groups(&both_refs, &inputs, 8).unwrap();
    assert_eq!(deduped[0].prefixes.len(), 1);
    assert_eq!(deduped[0].packed.len(), 1);
    let precise = filter::build_groups(&both_refs, &inputs, 16).unwrap();
    assert_eq!(precise[0].prefixes.len(), 2);
    assert_eq!(precise[0].packed.len(), 4);

    let mut h = trace(Shape::Guarded);
    for delivery in h.pages[0].as_array_mut().unwrap() {
        if delivery["position"] == json!(1) {
            for change in delivery["changes"].as_array_mut().unwrap() {
                change["edit"]["Put"] = json!(first);
            }
        }
    }
    let (slots, docs) = load(&h).unwrap();
    let terms: Vec<&BTreeSet<String>> = slots[0].iter().map(|slot| &slot.terms).collect();
    let bytes: Vec<u64> = slots[0].iter().map(|slot| slot.input_bytes).collect();
    let corpus = query::Corpus::new(query::latest_docs(&docs, 8).unwrap()).unwrap();
    assert!(corpus.search_terms(&query).unwrap().is_empty());
    let empty_window: Vec<filter::EncodedGroup> = (0..WIDTH)
        .map(|_| filter::EncodedGroup {
            bits: 0,
            prefixes: vec![],
            packed: vec![],
        })
        .collect();
    for (mode, expected_position) in [(8u8, true), (16u8, false)] {
        let window = filter::build_groups(&terms, &bytes, mode).unwrap();
        let windows = vec![window, empty_window.clone(), empty_window.clone()];
        let (positions, fetched) = candidate_positions(&windows, &slots, 8, &query).unwrap();
        assert_eq!(positions.contains(&1), expected_position);
        if expected_position {
            assert!(fetched >= slots[0][0].input_bytes);
        }
    }
}

#[test]
fn minimize_breaks_ties_by_packed_bytes_then_lexicographic_widths() {
    let zero = vec![filter::Choice {
        bits: 0,
        cost: 0,
        packed: 0,
    }];
    let mut options = vec![zero.clone(); WIDTH];
    options[0] = vec![
        filter::Choice {
            bits: 8,
            cost: 10,
            packed: 3,
        },
        filter::Choice {
            bits: 12,
            cost: 10,
            packed: 2,
        },
        filter::Choice {
            bits: 0,
            cost: 5,
            packed: 9,
        },
    ];
    options[1] = vec![
        filter::Choice {
            bits: 16,
            cost: 4,
            packed: 4,
        },
        filter::Choice {
            bits: 8,
            cost: 4,
            packed: 4,
        },
    ];
    let (widths, cost, packed) = filter::minimize(&options, 6).unwrap();
    assert_eq!(widths, [12, 8, 0, 0, 0, 0, 0, 0]);
    assert_eq!(cost, 14);
    assert_eq!(packed, 6);
}

#[test]
fn proposal_probes_have_exact_fields_cuts_digests_and_mode_independent_answers() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = trace(shape);
        let scan = expected(&h, 0).unwrap();
        let adaptive = expected(&h, 255).unwrap();
        assert_eq!(scan.oracle_groups, adaptive.oracle_groups);
        assert!(adaptive.oracle_groups > 0);
        assert!(scan.oracle_groups > 0);
        let fields = [
            "answers_sha256",
            "bytes",
            "candidates_sha256",
            "cut",
            "groups",
            "hits",
            "queries",
        ];
        let objects = adaptive.probes.as_array().unwrap();
        assert_eq!(objects.len(), 4);
        for object in objects {
            let map = object.as_object().unwrap();
            let mut keys: Vec<&str> = map.keys().map(String::as_str).collect();
            keys.sort_unstable();
            assert_eq!(keys, fields.to_vec());
            assert!(object["cut"].is_u64());
            assert!(object["queries"].is_u64());
            assert!(object["groups"].is_u64());
            assert!(object["bytes"].is_u64());
            assert!(object["hits"].is_u64());
            assert!(is_sha256(object["answers_sha256"].as_str().unwrap()));
            assert!(is_sha256(object["candidates_sha256"].as_str().unwrap()));
        }
        assert_eq!(
            objects
                .iter()
                .map(|o| o["cut"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            vec![8, 16, 24, 24]
        );
        for object in &objects[..=2] {
            assert_eq!(object["queries"], json!(2));
        }
        let (_, docs) = load(&h).unwrap();
        let corpus = query::Corpus::new(query::latest_docs(&docs, 24).unwrap()).unwrap();
        let terms = corpus.terms();
        assert_eq!(
            objects[3]["queries"].as_u64().unwrap() as usize,
            terms.len() + 256
        );
        let scan_objects = scan.probes.as_array().unwrap();
        for (left, right) in objects.iter().zip(scan_objects) {
            assert_eq!(left["answers_sha256"], right["answers_sha256"]);
            assert_eq!(left["hits"], right["hits"]);
        }
        assert!(objects[3]["groups"].as_u64().unwrap() >= adaptive.oracle_groups);

        let (slots, _) = load(&h).unwrap();
        let input_bytes =
            |g: usize, i: usize| serde_json::to_vec(&h.runs[g].inputs[i]).unwrap().len() as u64;
        for (index, cut) in CUTS.iter().enumerate() {
            let committed: Vec<(usize, usize)> = (0..=((*cut - 1) as usize))
                .filter(|&idx| slots[idx / WIDTH][idx % WIDTH].committed)
                .map(|idx| (idx / WIDTH, idx % WIDTH))
                .collect();
            let positions: Vec<u64> = committed
                .iter()
                .map(|&(g, i)| (g * WIDTH + i + 1) as u64)
                .collect();
            let queries = scan_objects[index]["queries"].as_u64().unwrap();
            let bytes: u64 = committed.iter().map(|&(g, i)| input_bytes(g, i)).sum();
            assert_eq!(
                scan_objects[index]["groups"].as_u64().unwrap(),
                queries * positions.len() as u64
            );
            assert_eq!(
                scan_objects[index]["bytes"].as_u64().unwrap(),
                queries * bytes
            );
            let candidates = vec![positions; queries as usize];
            assert_eq!(
                scan_objects[index]["candidates_sha256"].as_str().unwrap(),
                digest_of(&candidates).unwrap()
            );
        }
    }
}

#[test]
fn malformed_truncated_and_missing_history_is_rejected() {
    let h = trace(Shape::Reply);
    let out = expected(&h, 16).unwrap();
    for trailer in &out.trailers {
        assert!(parse_trailer(trailer).is_ok());
        assert!(parse_trailer(&trailer[..trailer.len() - 1]).is_err());
        assert!(parse_trailer(&trailer[..0]).is_err());
        assert!(parse_trailer(&trailer[..trailer.len() / 2]).is_err());
        let mut extra = trailer.clone();
        extra.push(0);
        assert!(parse_trailer(&extra).is_err());
    }
    for mode in [1u8, 4, 7, 24, 254] {
        assert!(expected(&h, mode).is_err());
    }
    let mut truncated_runs = trace(Shape::Guarded);
    truncated_runs.runs.truncate(2);
    assert!(expected(&truncated_runs, 8).is_err());
    let mut truncated_pages = trace(Shape::Guarded);
    truncated_pages.pages.truncate(2);
    assert!(expected(&truncated_pages, 8).is_err());
    let mut bad_claims = trace(Shape::Guarded);
    bad_claims.runs[0].claims.truncate(7);
    assert!(expected(&bad_claims, 8).is_err());
    let mut unknown_verdict = trace(Shape::Guarded);
    unknown_verdict.runs[0].claims[0].1 = "Unknown";
    assert!(expected(&unknown_verdict, 8).is_err());
    let mut bad_page = trace(Shape::Guarded);
    bad_page.pages[0] = json!({"not": "array"});
    assert!(expected(&bad_page, 8).is_err());
    let mut bad_delivery = trace(Shape::Guarded);
    bad_delivery.pages[0][0]
        .as_object_mut()
        .unwrap()
        .remove("position");
    assert!(expected(&bad_delivery, 8).is_err());
    let mut missing_changes = trace(Shape::Guarded);
    missing_changes.pages[0][0]
        .as_object_mut()
        .unwrap()
        .remove("changes");
    assert!(expected(&missing_changes, 8).is_err());
    let mut empty_changes = trace(Shape::Guarded);
    empty_changes.pages[0][0]["changes"] = json!([]);
    assert!(expected(&empty_changes, 8).is_err());
    let mut bad_edit = trace(Shape::Guarded);
    bad_edit.pages[0][0]["changes"][0]["edit"] = json!({"Delete": true});
    assert!(expected(&bad_edit, 8).is_err());
    let mut wrong_position = trace(Shape::Guarded);
    wrong_position.pages[0][0]["changes"][0]["id"]["transaction"] = json!(999);
    assert!(expected(&wrong_position, 8).is_err());
}
