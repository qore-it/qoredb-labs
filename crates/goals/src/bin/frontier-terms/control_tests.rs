//! Witness tests for synthetic controls.

use crate::control::{synthetic_false_absence, synthetic_statistics_reversal};

#[test]
fn synthetic_false_absence_is_visible_and_implemented_path_recovers() {
    let value = synthetic_false_absence();
    assert_eq!(value["synthetic"], true);
    assert!(value["oracle_hits"].as_array().unwrap().len() == 1);
    assert!(
        value["no_fallback_shortcut_hits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(value["implemented_hits"].as_array().unwrap().len(), 1);
    assert_eq!(value["refused_representatives"], 1);
    assert_eq!(value["false_absence"], false);
}

#[test]
fn synthetic_statistics_reversal_flips_the_top_document() {
    let value = synthetic_statistics_reversal();
    assert_eq!(value["order_reverses"], true);
    assert_eq!(value["cached_statistics_wrong"], true);
}
