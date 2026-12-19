use std::collections::BTreeSet;

use serde_json::json;

use super::*;

fn pass(id: &str, features: [u16; 7]) -> Candidate {
    Candidate {
        id: id.to_string(),
        features,
        survives: true,
        blockers: 0,
    }
}

fn fail(id: &str, features: [u16; 7], blockers: u16) -> Candidate {
    Candidate {
        id: id.to_string(),
        features,
        survives: false,
        blockers,
    }
}

fn encode(index: usize) -> [u16; 7] {
    let mut value = index as u16;
    let mut features = [0u16; 7];
    for slot in &mut features {
        *slot = value % 4;
        value /= 4;
    }
    features
}

#[test]
fn refuses_invalid_inventory_and_budget() {
    assert!(compare(&[], 1).is_err());
    let one = pass("a", [0; 7]);
    assert!(compare(std::slice::from_ref(&one), 0).is_err());
    assert!(compare(&[one], MAX_BUDGET + 1).is_err());

    let duplicate_id = vec![pass("a", [0; 7]), pass("a", [1; 7])];
    assert!(matches!(
        compare(&duplicate_id, 1),
        Err(crate::GoalError::Invalid(_))
    ));
    let duplicate_features = vec![pass("a", [2; 7]), pass("b", [2; 7])];
    assert!(compare(&duplicate_features, 1).is_err());

    let inconsistent = vec![
        Candidate {
            id: "a".into(),
            features: [0; 7],
            survives: true,
            blockers: 1,
        },
        Candidate {
            id: "b".into(),
            features: [1; 7],
            survives: false,
            blockers: 0,
        },
    ];
    assert!(compare(&inconsistent, 1).is_err());

    let too_many: Vec<_> = (0..=MAX_CANDIDATES)
        .map(|index| pass(&format!("c{index}"), [index as u16, 0, 0, 0, 0, 0, 0]))
        .collect();
    assert!(compare(&too_many, 1).is_err());
}

#[test]
fn skips_without_inventory_or_adaptation_headroom() {
    let items: Vec<_> = (0..4)
        .map(|index| pass(&format!("c{index}"), encode(index)))
        .collect();
    let exhausted = compare(&items, 4).expect("skip result");
    assert_eq!(exhausted["learned"], false);
    assert_eq!(exhausted["skip_reason"], "no_inventory_headroom");
    assert_eq!(exhausted["comparison"]["outcome"], "skipped");
    assert_eq!(exhausted["comparison"]["recommendation"], "none");
    assert_eq!(exhausted["baseline"]["evaluations"], 0);
    assert_eq!(exhausted["oracle_ceiling"], 4);

    let over = compare(&items, 10).expect("skip result");
    assert_eq!(over["skip_reason"], "no_inventory_headroom");

    let tiny = compare(&items, 1).expect("skip result");
    assert_eq!(tiny["learned"], false);
    assert_eq!(tiny["skip_reason"], "no_adaptation_budget");
    assert_eq!(tiny["comparison"]["recommendation"], "none");
}

#[test]
fn permutation_stable_and_unseen_labels_isolated() {
    let items: Vec<_> = (0..30)
        .map(|index| {
            let features = encode(index);
            let survives = features[0] == 0 && features[1] <= 1 && features[2] != 3;
            if survives {
                pass(&format!("c{index:02}"), features)
            } else {
                fail(&format!("c{index:02}"), features, 1 + index as u16 % 5)
            }
        })
        .collect();
    let baseline = compare(&items, 10).expect("base");
    assert_eq!(baseline["learned"], true);
    assert_eq!(baseline["baseline"]["evaluations"], 10);
    assert_eq!(baseline["learner"]["evaluations"], 10);

    let mut reversed = items.clone();
    reversed.reverse();
    assert_eq!(baseline, compare(&reversed, 10).expect("permuted"));

    let chosen: BTreeSet<String> = baseline["learner"]["chosen_ids"]
        .as_array()
        .expect("ids")
        .iter()
        .map(|value| value.as_str().expect("string").to_string())
        .collect();
    let mutated: Vec<_> = items
        .into_iter()
        .map(|mut item| {
            if !chosen.contains(&item.id) {
                item.survives = !item.survives;
                item.blockers = if item.survives { 0 } else { 1 };
            }
            item
        })
        .collect();
    let after = compare(&mutated, 10).expect("mutated");
    assert_eq!(
        baseline["learner"]["chosen_ids"],
        after["learner"]["chosen_ids"]
    );
    assert_eq!(
        baseline["baseline"]["chosen_ids"],
        after["baseline"]["chosen_ids"]
    );
    assert_eq!(baseline["shared_prefix"], after["shared_prefix"]);
}

#[test]
fn learner_improves_over_maximin_on_clustered_survivors() {
    let items: Vec<_> = (0..64)
        .map(|index| {
            let bits = index as u16;
            let mut features = [0u16; 7];
            for (bit, slot) in features.iter_mut().take(6).enumerate() {
                *slot = (bits >> bit) & 1;
            }
            let survives = bits.count_ones() <= 1;
            if survives {
                pass(&format!("c{index:02}"), features)
            } else {
                fail(&format!("c{index:02}"), features, 1 + index as u16 % 4)
            }
        })
        .collect();
    let result = compare(&items, 12).expect("comparison");
    assert_eq!(result["learned"], true);
    assert_eq!(result["shared_prefix"]["length"], 3);
    assert_eq!(result["oracle_ceiling"], 7);
    let baseline_survivors = result["baseline"]["distinct_survivors"]
        .as_u64()
        .expect("count");
    let learner_survivors = result["learner"]["distinct_survivors"]
        .as_u64()
        .expect("count");
    assert!(learner_survivors > baseline_survivors, "{result:#}");
    assert!(learner_survivors <= result["oracle_ceiling"].as_u64().unwrap());
    assert_eq!(result["comparison"]["outcome"], "learner_ahead");
    assert_eq!(result["comparison"]["recommendation"], "fresh_holdout_only");
    assert_eq!(result["promotion"], false);
    assert_eq!(result["advisory"], true);
    assert_eq!(result["safety_change"], false);
    assert_eq!(result["mode"], "simulated_replay_only");
    assert_eq!(
        result["learner"]["failed_evaluations"].as_u64().unwrap() + learner_survivors,
        12
    );
    assert_eq!(result["learner"]["first_hit"], 1);
    assert!(result["learner"]["blocker_diversity"].as_u64().unwrap() > 0);
}

#[test]
fn handles_no_survivors_and_all_survivors() {
    let none: Vec<_> = (0..8)
        .map(|index| fail(&format!("c{index}"), encode(index), 1 + index as u16 % 3))
        .collect();
    let failed = compare(&none, 4).expect("all fail");
    assert_eq!(failed["learned"], false);
    assert_eq!(failed["skip_reason"], "no_oracle_headroom");
    assert_eq!(failed["oracle_ceiling"], 0);
    assert_eq!(failed["baseline"]["distinct_survivors"], 0);
    assert_eq!(failed["learner"]["distinct_survivors"], 0);
    assert_eq!(failed["baseline"]["first_hit"], Value::Null);
    assert_eq!(failed["learner"]["first_hit"], Value::Null);
    assert_eq!(failed["learner"]["evaluations"], 0);
    assert_eq!(failed["baseline"]["failed_evaluations"], 4);
    assert_eq!(failed["comparison"]["outcome"], "skipped");
    assert!(
        failed["diagnostics"]
            .as_array()
            .unwrap()
            .contains(&json!("no_true_survivors"))
    );

    let all: Vec<_> = (0..8)
        .map(|index| pass(&format!("c{index}"), encode(index)))
        .collect();
    let every = compare(&all, 4).expect("all pass");
    assert_eq!(every["oracle_ceiling"], 4);
    assert_eq!(every["baseline"]["distinct_survivors"], 4);
    assert_eq!(every["learner"]["evaluations"], 0);
    assert_eq!(every["baseline"]["first_hit"], 1);
    assert_eq!(every["learner"]["failed_evaluations"], 0);
    assert_eq!(every["skip_reason"], "no_oracle_headroom");
}
