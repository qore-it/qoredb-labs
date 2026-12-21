use std::{
    fs,
    path::{Path, PathBuf},
};

use qoredb_goals::GoalError;

use crate::support::{
    Fixture, api_inspect, api_lookup, api_record, built, entry_names, event, failure, pin,
    proposal, rev, write_ledger,
};

fn ledger(root: &Path, name: &str, entries: &[Vec<u8>]) -> PathBuf {
    let path = root.join(name);
    write_ledger(&path, entries);
    path
}

fn inspect_error(path: &Path) -> String {
    failure(api_inspect(path, None, None, None)).to_string()
}

fn history_error(registry: &Path, history: &Path) -> String {
    failure(api_inspect(registry, Some(history), None, None)).to_string()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn pins_and_damaged_and_truncated_ledgers_are_rejected() {
    let mut fixture = Fixture::new();
    let first = fixture.register_source("labs", &rev('a'), "src-damage-one");
    let second = fixture.register_source("labs-next", &rev('b'), "src-damage-two");
    fixture.record_ok(event(
        "r1",
        &first,
        100,
        "r1-history-build",
        built(&rev('a'), "r1-history-binary"),
    ));
    fixture.record_ok(event(
        "r2",
        &second,
        110,
        "r2-history-build",
        built(&rev('b'), "r2-history-binary"),
    ));
    let full_head = fixture.history_head.clone();
    let raw_one = fs::read(fixture.registry.join("00000001.json")).unwrap();
    let raw_two = fs::read(fixture.registry.join("00000002.json")).unwrap();
    let raw_history_one = fs::read(fixture.history.join("00000001.json")).unwrap();

    let expected = proposal("labs", &rev('a'), "src-damage-one");
    assert_eq!(api_lookup(&fixture.registry, &first).unwrap(), expected);
    let unknown = failure(api_lookup(&fixture.registry, &pin("missing-source")));
    assert!(matches!(unknown, GoalError::NotFound(_)));
    assert!(unknown.to_string().contains("unknown source pin"));

    let mut long = first.clone();
    long.push('0');
    for bad in [
        String::new(),
        "0".repeat(64),
        "A".repeat(64),
        first[..63].to_string(),
        long,
        "g".repeat(64),
        "not-a-pin".into(),
    ] {
        let error = failure(api_lookup(&fixture.registry, &bad)).to_string();
        assert!(error.contains("invalid source pin"), "{bad:?}: {error}");
    }

    let missing = fixture.root.path().join("missing-registry");
    let error = failure(api_inspect(&missing, None, None, None));
    assert!(matches!(error, GoalError::NotFound(_)));
    assert!(error.to_string().contains("does not exist"));

    let gap = fixture.root.path().join("damaged-gap");
    fs::create_dir(&gap).unwrap();
    fs::write(gap.join("00000001.json"), &raw_one).unwrap();
    fs::write(gap.join("00000003.json"), &raw_two).unwrap();
    assert!(inspect_error(&gap).contains("sequence gap"));

    let mut truncated = raw_one.clone();
    truncated.pop();
    let cut = ledger(fixture.root.path(), "damaged-cut", &[truncated]);
    assert!(inspect_error(&cut).contains("newline-terminated"));

    let value: serde_json::Value = serde_json::from_slice(&raw_one).unwrap();
    let mut compact = serde_json::to_vec(&value).unwrap();
    compact.push(b'\n');
    let noncanonical = ledger(fixture.root.path(), "damaged-compact", &[compact]);
    assert!(inspect_error(&noncanonical).contains("noncanonical registry entry"));

    let shifted_sequence = text(&raw_one).replace("\"sequence\": 1", "\"sequence\": 2");
    assert_ne!(shifted_sequence, text(&raw_one));
    let sequence_dir = ledger(
        fixture.root.path(),
        "damaged-sequence",
        &[shifted_sequence.into_bytes()],
    );
    assert!(inspect_error(&sequence_dir).contains("schema, sequence or predecessor mismatch"));

    let raw_two_text = text(&raw_two);
    assert!(raw_two_text.contains(&first));
    let wrong_predecessor = raw_two_text.replace(&first, &pin("wrong-predecessor"));
    let predecessor_dir = ledger(
        fixture.root.path(),
        "damaged-predecessor",
        &[raw_one.clone(), wrong_predecessor.into_bytes()],
    );
    assert!(inspect_error(&predecessor_dir).contains("schema, sequence or predecessor mismatch"));

    let extra_file = ledger(
        fixture.root.path(),
        "damaged-extra-file",
        std::slice::from_ref(&raw_one),
    );
    fs::write(extra_file.join("marker"), b"x\n").unwrap();
    assert!(inspect_error(&extra_file).contains("unexpected ledger file marker"));

    let mut oversize = vec![b' '; 64 * 1024 + 1];
    oversize.push(b'\n');
    let oversized = ledger(fixture.root.path(), "damaged-oversize", &[oversize]);
    assert!(inspect_error(&oversized).contains("entry bound"));

    let changed = text(&raw_one).replace("\"files\": 42", "\"files\": 43");
    assert_ne!(changed, text(&raw_one));
    let changed_dir = ledger(
        fixture.root.path(),
        "changed-source-content",
        &[changed.into_bytes()],
    );
    api_inspect(&changed_dir, None, None, None).unwrap();
    let lookup_error = failure(api_lookup(&changed_dir, &first));
    assert!(matches!(lookup_error, GoalError::NotFound(_)));
    let binding_error = history_error(&changed_dir, &fixture.history);
    assert!(binding_error.contains("production references unknown source"));

    let truncated_history = ledger(fixture.root.path(), "truncated-history", &[raw_history_one]);
    let truncated = api_inspect(&fixture.registry, Some(&truncated_history), None, None).unwrap();
    assert_eq!(truncated.events.unwrap().total, 1);
    let error = failure(api_inspect(
        &fixture.registry,
        Some(&truncated_history),
        None,
        Some(&full_head),
    ))
    .to_string();
    assert!(error.contains("pinned history is not a prefix"));
    let error = failure(api_record(
        &fixture.registry,
        &truncated_history,
        &full_head,
        event(
            "r3",
            &first,
            120,
            "r3-truncated-build",
            built(&rev('c'), "r3-history-binary"),
        ),
    ))
    .to_string();
    assert!(error.contains("head mismatch"));

    let truncated_registry = ledger(fixture.root.path(), "truncated-registry", &[raw_one]);
    let missing_pin = failure(api_lookup(&truncated_registry, &second));
    assert!(matches!(missing_pin, GoalError::NotFound(_)));
    let error = history_error(&truncated_registry, &fixture.history);
    assert!(error.contains("production references unknown source"));
    assert_eq!(entry_names(&fixture.registry).len(), 2);
    assert_ne!(first, second);
}
