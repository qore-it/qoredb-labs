//! Model tests for tokenization, parsing, forks and policy order.

use crate::model::*;
use crate::parse::parse;

const FIXTURE: &str = r#"[
      {"intent":{"actor":0,"request":{"id":1,"base":{"branch":0,
        "cut":{"domain":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "epoch":1,"group":0,"through":0,"checkpoint":2,"commitment":"aa"},"policy":0},
        "action":{"Update":[{"key":0,"time":100,"edit":{"Put":"Red apple"}},
                            {"key":1,"time":90,"edit":{"Put":"red red pear"}}]}}},
        "receipt":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "sequence":1,"events":2},"verdict":null},
      {"intent":{"actor":0,"request":{"id":2,"base":{"branch":0,
        "cut":{"domain":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "epoch":1,"group":1,"through":1,"checkpoint":3,"commitment":"bb"},"policy":0},
        "action":{"Fork":{"child":1,"owner":7}}}},
        "receipt":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "sequence":2,"events":0},"verdict":null},
      {"intent":{"actor":7,"request":{"id":3,"base":{"branch":1,
        "cut":{"domain":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "epoch":1,"group":2,"through":2,"checkpoint":4,"commitment":"cc"},"policy":0},
        "action":{"Update":[{"key":0,"time":50,"edit":{"Delete":"withdrawn"}}]}}},
        "receipt":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "sequence":3,"events":1},"verdict":null},
      {"intent":{"actor":0,"request":{"id":4,"base":{"branch":0,
        "cut":{"domain":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "epoch":1,"group":3,"through":3,"checkpoint":5,"commitment":"dd"},"policy":0},
        "action":{"Policy":{"Erase":1}}}},
        "receipt":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],
        "sequence":4,"events":0},"verdict":null}
    ]"#;

#[test]
fn words_normalize_and_keep_offsets() {
    let text = "Red\tred  pear";
    let found = words(text);
    let pairs: Vec<_> = found
        .iter()
        .map(|w| (w.norm.as_str(), w.start, w.end))
        .collect();
    assert_eq!(pairs, vec![("red", 0, 3), ("red", 4, 7), ("pear", 9, 13)]);
    assert_eq!(token_count(text), 3);
}

#[test]
fn parses_versions_forks_and_policy_chain() {
    let history = parse(FIXTURE.as_bytes()).expect("valid fixture");
    assert_eq!(history.max_position, 4);
    assert_eq!(history.forks.len(), 1);
    assert_eq!(history.fork_for(1).unwrap().base_through, 1);
    assert_eq!(history.policy_tip, 4);
    assert_eq!(history.transactions[0].versions.len(), 2);
    assert_eq!(history.transactions[0].cut.through, 0);
    assert!(matches!(
        history.transactions[2].versions[0].edit,
        Edit::Delete
    ));
    assert!(matches!(history.policies[0].change, PolicyChange::Erase(1)));
}

#[test]
fn rejects_a_stale_base_policy() {
    let altered = FIXTURE.replace(
        "\"policy\":0},\n        \"action\":{\"Policy\"",
        "\"policy\":9},\n        \"action\":{\"Policy\"",
    );
    assert!(parse(altered.as_bytes()).is_err());
}

#[test]
fn branch_versions_inherit_only_the_fork_prefix() {
    let history = parse(FIXTURE.as_bytes()).expect("valid fixture");
    let private = history.branch_versions(1, 3).unwrap();
    assert_eq!(private.len(), 3);
    assert_eq!(
        private[0].id,
        VersionId {
            branch: 0,
            position: 1,
            ordinal: 0
        }
    );
    assert_eq!(
        private[1].id,
        VersionId {
            branch: 0,
            position: 1,
            ordinal: 1
        }
    );
    assert_eq!(
        private[2].id,
        VersionId {
            branch: 1,
            position: 3,
            ordinal: 0
        }
    );
    let root = history.branch_versions(0, 1).unwrap();
    assert_eq!(root.len(), 2);
}

#[test]
fn rejects_a_private_write_by_the_wrong_owner() {
    let altered = FIXTURE.replace("\"intent\":{\"actor\":7", "\"intent\":{\"actor\":8");
    assert!(parse(altered.as_bytes()).is_err());
}

#[test]
fn aborts_do_not_install_terms_and_the_receipt_must_agree() {
    let mut rows: serde_json::Value = serde_json::from_str(FIXTURE).unwrap();
    rows[0]["verdict"] = "Conflict".into();
    assert!(parse(&serde_json::to_vec(&rows).unwrap()).is_err());
    rows[0]["receipt"]["events"] = 0.into();
    let checked = parse(&serde_json::to_vec(&rows).unwrap()).unwrap();
    assert!(checked.transactions[0].versions.is_empty());
    assert!(checked.branch_versions(0, 3).unwrap().is_empty());
    rows[0]["intent"]["request"]["base"]["cut"]["domain"][0] = 100.into();
    assert!(parse(&serde_json::to_vec(&rows).unwrap()).is_err());
}

#[test]
fn block_withdraws_a_branch_not_a_root_document_with_the_same_number() {
    use crate::corpus::{GrantScope, Selection, View, materialize};
    let mut history = parse(FIXTURE.as_bytes()).unwrap();
    history.policies[0].change = PolicyChange::Block(1, true);
    let mut v = View {
        name: "test",
        branch: 0,
        cut: 3,
        selection: Selection::Latest,
        scope: GrantScope::Current,
    };
    let docs = materialize(&history, &v).unwrap().docs;
    assert!(docs.iter().any(|doc| doc.key == 1));
    v.branch = 1;
    assert!(materialize(&history, &v).is_err());
    history.policies[0].change = PolicyChange::Block(1, false);
    assert!(materialize(&history, &v).is_ok());
}
