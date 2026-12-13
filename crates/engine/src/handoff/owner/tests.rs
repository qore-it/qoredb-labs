use super::*;

fn scratch(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join(name);
    (tmp, root)
}

#[test]
fn digest_matches_sha256_vectors() {
    assert_eq!(
        digest("abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        digest(""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(digest("ab").len(), DIGEST_HEX_BYTES);
}

#[test]
fn put_stages_two_objects_in_one_commit() {
    let (_tmp, root) = scratch("put");
    let mut owner = Owner::create(&root).unwrap();
    assert_eq!(owner.store.info().expect("info").head, 1);
    let first = "fragment-a".to_owned();
    let second = "fragment-b".to_owned();
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec![first.clone(), second.clone()],
        }),
        Ok(String::new())
    );
    let info = owner.store.info().expect("info");
    assert_eq!(info.head, 2, "one internal commit per Put");
    assert_eq!(info.events, 3, "epoch event plus two object events");
    for object in [&first, &second] {
        let key = digest(object);
        assert_eq!(
            owner.handle(Call::Get { key: key.clone() }),
            Ok(object.clone())
        );
        assert_eq!(
            owner.handle(Call::Get {
                key: key.to_uppercase()
            }),
            Err(Refusal::Corrupt),
            "keys are lowercase hex"
        );
    }
}

#[test]
fn repeated_put_is_idempotent() {
    let (_tmp, root) = scratch("repeat");
    let mut owner = Owner::create(&root).unwrap();
    let call = Call::Put {
        epoch: 1,
        objects: vec!["alpha".to_owned(), "beta".to_owned()],
    };
    assert_eq!(owner.handle(call.clone()), Ok(String::new()));
    let head = owner.store.info().expect("info").head;
    assert_eq!(owner.handle(call), Ok(String::new()));
    assert_eq!(
        owner.store.info().expect("info").head,
        head,
        "no second commit for the same objects"
    );
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec!["alpha".to_owned(), "beta".to_owned()],
        }),
        Ok(String::new()),
        "retry after a lost answer stays idempotent"
    );
}

#[test]
fn put_checks_durable_epoch_even_on_retry() {
    let (_tmp, root) = scratch("stale-put");
    let mut owner = Owner::create(&root).unwrap();
    assert_eq!(owner.handle(Call::Fence { epoch: 2 }), Ok(String::new()));
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec!["late".to_owned()],
        }),
        Err(Refusal::Stale)
    );
    let head = owner.store.info().expect("info").head;
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 2,
            objects: vec!["late".to_owned()],
        }),
        Ok(String::new())
    );
    assert_eq!(owner.store.info().expect("info").head, head + 1);
    assert_eq!(
        owner.handle(Call::Get {
            key: digest("late")
        }),
        Ok("late".to_owned())
    );
}

#[test]
fn fence_is_idempotent_and_never_downgrades() {
    let (_tmp, root) = scratch("fence");
    let mut owner = Owner::create(&root).unwrap();
    assert_eq!(owner.handle(Call::Fence { epoch: 1 }), Ok(String::new()));
    assert_eq!(owner.handle(Call::Fence { epoch: 2 }), Ok(String::new()));
    let head = owner.store.info().expect("info").head;
    assert_eq!(owner.handle(Call::Fence { epoch: 2 }), Ok(String::new()));
    assert_eq!(owner.store.info().expect("info").head, head);
    assert_eq!(owner.handle(Call::Fence { epoch: 1 }), Err(Refusal::Stale));
    assert_eq!(owner.handle(Call::Fence { epoch: 0 }), Err(Refusal::Stale));
}

#[test]
fn reopen_serves_staged_objects_and_fenced_epoch() {
    let (_tmp, root) = scratch("reopen");
    let mut owner = Owner::create(&root).unwrap();
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec!["kept".to_owned()],
        }),
        Ok(String::new())
    );
    assert_eq!(owner.handle(Call::Fence { epoch: 3 }), Ok(String::new()));
    drop(owner);
    let mut reopened = Owner::open(&root).unwrap();
    assert_eq!(
        reopened.handle(Call::Get {
            key: digest("kept")
        }),
        Ok("kept".to_owned())
    );
    assert_eq!(
        reopened.handle(Call::Put {
            epoch: 1,
            objects: vec!["old".to_owned()],
        }),
        Err(Refusal::Stale)
    );
    assert_eq!(
        reopened.handle(Call::Put {
            epoch: 3,
            objects: vec!["fresh".to_owned()],
        }),
        Ok(String::new())
    );
}

#[test]
fn get_refuses_absent_and_misdirected_content() {
    let (_tmp, root) = scratch("corrupt");
    let mut owner = Owner::create(&root).unwrap();
    assert_eq!(
        owner.handle(Call::Get {
            key: digest("never-staged")
        }),
        Err(Refusal::Unavailable)
    );
    assert_eq!(
        owner.handle(Call::Get {
            key: "not-a-digest".to_owned()
        }),
        Err(Refusal::Corrupt)
    );
    let honest_key = digest("honest");
    let forged = CommitRequest {
        request_id: "handoff/test/forged".to_owned(),
        mutations: vec![Mutation {
            entity: honest_key.clone(),
            event_time: None,
            operation: Operation::Put {
                payload: "forged".to_owned(),
            },
        }],
    };
    owner.store.commit(&forged).expect("forged commit");
    assert_eq!(
        owner.handle(Call::Get { key: honest_key }),
        Err(Refusal::Corrupt)
    );
}

#[test]
fn put_refuses_invalid_object_sets() {
    let (_tmp, root) = scratch("invalid");
    let mut owner = Owner::create(&root).unwrap();
    let head = owner.store.info().expect("info").head;
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
        }),
        Err(Refusal::Corrupt)
    );
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec![String::new()],
        }),
        Err(Refusal::Corrupt)
    );
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: Vec::new(),
        }),
        Ok(String::new())
    );
    assert_eq!(owner.store.info().expect("info").head, head);
}

#[test]
fn duplicate_object_in_one_put_is_staged_once() {
    let (_tmp, root) = scratch("duplicate");
    let mut owner = Owner::create(&root).unwrap();
    let head = owner.store.info().expect("info").head;
    assert_eq!(
        owner.handle(Call::Put {
            epoch: 1,
            objects: vec!["same".to_owned(), "same".to_owned()],
        }),
        Ok(String::new())
    );
    assert_eq!(owner.store.info().expect("info").head, head + 1);
    assert_eq!(
        owner.handle(Call::Get {
            key: digest("same")
        }),
        Ok("same".to_owned())
    );
}

#[test]
fn call_and_refusal_round_trip_through_json() {
    let calls = [
        Call::Put {
            epoch: 1,
            objects: vec!["x".to_owned()],
        },
        Call::Get { key: digest("x") },
        Call::Fence { epoch: 2 },
    ];
    for call in calls {
        let encoded = serde_json::to_string(&call).expect("encode");
        let decoded: Call = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded, call);
    }
    for refusal in [Refusal::Stale, Refusal::Unavailable, Refusal::Corrupt] {
        let encoded = serde_json::to_string(&refusal).expect("encode");
        let decoded: Refusal = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(decoded, refusal);
    }
}

#[test]
fn open_refuses_a_scan_mode_store() {
    let (_tmp, root) = scratch("scan");
    drop(Store::create_with_recovery(&root, options(), RecoveryMode::Scan).expect("scan store"));
    assert!(matches!(Owner::open(&root), Err(Refusal::Corrupt)));
}

#[test]
fn open_refuses_a_store_without_an_epoch() {
    let (_tmp, root) = scratch("no-epoch");
    drop(
        Store::create_with_recovery(&root, options(), RecoveryMode::AllocatorSnapshot)
            .expect("snapshot store"),
    );
    assert!(matches!(Owner::open(&root), Err(Refusal::Corrupt)));
}
