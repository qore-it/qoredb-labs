use super::super::Command;
use super::*;
use crate::PageLimits;
use crate::StoreOptions;
use crate::handoff::Pin;
use crate::handoff::branches::{Action, Edit, Request, View, Write};
use crate::handoff::owner::digest;

fn pin() -> Pin {
    Pin {
        domain: StoreId([3; 16]),
        epoch: 0,
        group: 0,
        through: 0,
        checkpoint: 0,
        commitment: String::new(),
    }
}

fn cmd(id: u64) -> Command {
    Command {
        actor: 0,
        request: Request {
            id,
            base: View {
                branch: 0,
                cut: pin(),
                policy: 0,
            },
            action: Action::Update(vec![Write {
                key: 1,
                time: 5,
                edit: Edit::Put(id.to_string()),
            }]),
        },
    }
}

fn genesis() -> Head {
    Head::initial(StoreId([3; 16]))
}

/// Builds one contiguous run of complete vote rows.
fn run(prior: &Head, ids: &[u64]) -> (Vec<Mutation>, Vec<Head>) {
    let mut head = prior.clone();
    let mut entries = Vec::new();
    let mut heads = Vec::new();
    for id in ids {
        let command = cmd(*id);
        let next = head.advance(&command).unwrap();
        entries.push(Mutation {
            entity: format!("vote/{}", next.digest),
            event_time: None,
            operation: Operation::Put {
                payload: encode(&Stored::Complete {
                    prior: head.clone(),
                    command,
                })
                .unwrap(),
            },
        });
        head = next;
        heads.push(head.clone());
    }
    (entries, heads)
}

fn created() -> (tempfile::TempDir, std::path::PathBuf, StoreId) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().to_path_buf();
    let id = Protected::create(&root).unwrap();
    (temp, root, id)
}

fn options() -> StoreOptions {
    super::super::storage::OPTIONS
}

#[test]
fn protects_votes_once_and_leaves_other_rows_alone() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (votes, heads) = run(&start, &[1, 2]);
    let mut entries = votes.clone();
    entries.push(Mutation {
        entity: "slot/1".into(),
        event_time: None,
        operation: Operation::Put {
            payload: "{}".into(),
        },
    });
    entries.push(Mutation {
        entity: "quorum/v1".into(),
        event_time: None,
        operation: Operation::Put {
            payload: "{}".into(),
        },
    });

    assert!(protected.stage(&mut entries).unwrap());
    let kept: Vec<&str> = entries.iter().map(|entry| entry.entity.as_str()).collect();
    assert_eq!(kept, ["slot/1", "quorum/v1"]);
    let bytes = protected.frames().unwrap();
    assert!(bytes > 0);

    let Stored::Complete { prior, command } = protected.load(&heads[1]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(prior, heads[0]);
    assert_eq!(command, cmd(2));

    let mut retry = votes.clone();
    assert!(!protected.stage(&mut retry).unwrap());
    assert!(retry.is_empty());
    assert_eq!(protected.frames().unwrap(), bytes);

    let Stored::Complete { prior, command } = protected.load(&heads[0]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(prior, start);
    assert_eq!(command, cmd(1));
}

#[test]
fn rebatched_partial_groups_write_only_novel_positions() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let (votes, heads) = run(&genesis(), &[1, 2, 3]);

    let mut first = votes[..2].to_vec();
    assert!(protected.stage(&mut first).unwrap());
    let after_first = protected.frames().unwrap();

    let mut rebatch = votes[1..].to_vec();
    assert!(protected.stage(&mut rebatch).unwrap());
    let after_second = protected.frames().unwrap();
    assert!(after_second > after_first);

    let mut retry = votes[1..].to_vec();
    assert!(!protected.stage(&mut retry).unwrap());
    assert_eq!(protected.frames().unwrap(), after_second);

    for head in &heads {
        assert!(matches!(protected.load(head), Ok(Stored::Complete { .. })));
    }

    drop(protected);
    let store = Store::open(root.join(super::DATA), options()).unwrap();
    assert_eq!(store.info().unwrap().head, 2);
    let cut = store.pin(None).unwrap();
    let page = store
        .history(
            cut,
            &format!("vote/{}", heads[1].digest),
            0,
            PageLimits::default(),
        )
        .unwrap();
    assert_eq!(page.items.len(), 1);
}

#[test]
fn identical_rows_in_one_group_are_one_immutable_write() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let (votes, heads) = run(&genesis(), &[1]);
    let mut entries = vec![votes[0].clone(), votes[0].clone()];
    assert!(protected.stage(&mut entries).unwrap());
    assert!(entries.is_empty());
    let bytes = protected.frames().unwrap();

    let mut retry = votes.clone();
    assert!(!protected.stage(&mut retry).unwrap());
    assert_eq!(protected.frames().unwrap(), bytes);
    assert!(matches!(
        protected.load(&heads[0]),
        Ok(Stored::Complete { .. })
    ));
}

#[test]
fn refuses_substitution_before_any_durable_write() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (left, _) = run(&start, &[1]);
    let (right, right_heads) = run(&start, &[2]);

    let mut mixed = left.clone();
    mixed[0].operation = right[0].operation.clone();
    let mut entries = mixed.clone();
    assert_eq!(protected.stage(&mut entries), Err(Failure::Corrupt));
    assert_eq!(entries, mixed);

    let mut forged = left.clone();
    forged[0].entity = format!("vote/{}", right_heads[0].digest);
    let mut entries = forged.clone();
    assert_eq!(protected.stage(&mut entries), Err(Failure::Corrupt));
    assert_eq!(entries, forged);

    let mut short = left.clone();
    short[0].entity = "vote/abc".into();
    let mut entries = short.clone();
    assert_eq!(protected.stage(&mut entries), Err(Failure::Invalid));
    assert_eq!(entries, short);

    assert_eq!(protected.frames().unwrap(), 0);

    let mut entries = left.clone();
    assert!(protected.stage(&mut entries).unwrap());
    assert!(entries.is_empty());
}

#[test]
fn load_requires_the_exact_cut_and_rejects_altered_bytes() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (votes, heads) = run(&start, &[1, 2]);
    let mut entries = votes.clone();
    assert!(protected.stage(&mut entries).unwrap());

    let missing = Head {
        slot: 3,
        digest: digest("missing"),
        policy: 0,
    };
    assert!(matches!(protected.load(&missing), Err(Failure::Corrupt)));

    let mut shifted = heads[0].clone();
    shifted.slot += 1;
    assert!(matches!(protected.load(&shifted), Err(Failure::Corrupt)));

    let mut policy = heads[0].clone();
    policy.policy += 1;
    assert!(matches!(protected.load(&policy), Err(Failure::Corrupt)));

    let swapped = Head {
        slot: heads[0].slot,
        digest: heads[1].digest.clone(),
        policy: 0,
    };
    assert!(matches!(protected.load(&swapped), Err(Failure::Corrupt)));

    let mut malformed = heads[0].clone();
    malformed.digest = "XYZ".into();
    assert!(matches!(protected.load(&malformed), Err(Failure::Invalid)));

    // A key that does not address its durable bytes must fail closed.
    let forged_head = start.advance(&cmd(9)).unwrap();
    let forged = encode(&Stored::Complete {
        prior: start.clone(),
        command: cmd(7),
    })
    .unwrap();
    // A canonical prefix with extra bytes changes the stored frame too.
    let addressed = start.advance(&cmd(7)).unwrap();
    let padded = format!("{forged}\n");

    drop(protected);
    let mut raw = Store::open(root.join(super::DATA), options()).unwrap();
    for (head, payload) in [(forged_head.clone(), forged), (addressed.clone(), padded)] {
        raw.commit(&CommitRequest {
            request_id: format!("forge/{}", head.digest),
            mutations: vec![Mutation {
                entity: format!("vote/{}", head.digest),
                event_time: None,
                operation: Operation::Put { payload },
            }],
        })
        .unwrap();
    }
    drop(raw);

    let protected = Protected::open(&root, id).unwrap();
    assert!(matches!(
        protected.load(&forged_head),
        Err(Failure::Corrupt)
    ));
    assert!(matches!(protected.load(&addressed), Err(Failure::Corrupt)));
}

#[test]
fn competing_alternatives_at_one_slot_stay_independent() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (red, red_heads) = run(&start, &[1]);
    let (blue, blue_heads) = run(&start, &[2]);
    assert_eq!(red_heads[0].slot, blue_heads[0].slot);
    assert_ne!(red_heads[0].digest, blue_heads[0].digest);

    // Two values at one position are not one contiguous run.
    let mut both = red.clone();
    both.extend(blue.clone());
    assert_eq!(protected.stage(&mut both), Err(Failure::Corrupt));
    assert_eq!(both.len(), 2);
    assert_eq!(protected.frames().unwrap(), 0);

    let mut first = red.clone();
    assert!(protected.stage(&mut first).unwrap());
    let mut second = blue.clone();
    assert!(protected.stage(&mut second).unwrap());

    let Stored::Complete { command, .. } = protected.load(&red_heads[0]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(command, cmd(1));
    let Stored::Complete { command, .. } = protected.load(&blue_heads[0]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(command, cmd(2));

    let mut again = blue.clone();
    assert!(!protected.stage(&mut again).unwrap());
    let Stored::Complete { command, .. } = protected.load(&red_heads[0]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(command, cmd(1));

    let (extended, next_heads) = run(&blue_heads[0], &[3]);
    let mut entries = extended.clone();
    assert!(protected.stage(&mut entries).unwrap());
    let Stored::Complete { prior, .. } = protected.load(&next_heads[0]).unwrap() else {
        panic!("frontier rows are complete")
    };
    assert_eq!(prior, blue_heads[0]);
}

#[test]
fn refuses_malformed_or_mixed_rows_before_writing() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (valid, heads) = run(&start, &[1]);

    let participant = format!(
        "{{\"participant\":{{\"prior\":{},\"guard\":\"{}\",\"total\":0,\"lanes\":[null,null]}}}}",
        encode(&start).unwrap(),
        digest("guard"),
    );
    let decoded: Stored = serde_json::from_str(&participant).unwrap();
    assert!(!matches!(decoded, Stored::Complete { .. }));

    let cases = [
        Mutation {
            entity: format!("vote/{}", heads[0].digest),
            event_time: None,
            operation: Operation::Put {
                payload: participant,
            },
        },
        Mutation {
            entity: format!("vote/{}", heads[0].digest),
            event_time: None,
            operation: Operation::Delete {
                reason: "not a vote".into(),
            },
        },
        Mutation {
            entity: format!("vote/{}", heads[0].digest),
            event_time: Some(1),
            operation: valid[0].operation.clone(),
        },
    ];

    for case in cases {
        let mut entries = vec![case.clone()];
        assert_eq!(protected.stage(&mut entries), Err(Failure::Invalid));
        assert_eq!(entries, vec![case]);
    }

    // A good row in the same batch must not be stripped or written early.
    let bad = Mutation {
        entity: "vote/zz".into(),
        event_time: None,
        operation: valid[0].operation.clone(),
    };
    let mut entries = vec![valid[0].clone(), bad.clone()];
    assert_eq!(protected.stage(&mut entries), Err(Failure::Invalid));
    assert_eq!(entries, vec![valid[0].clone(), bad]);
    assert_eq!(protected.frames().unwrap(), 0);

    let mut entries = valid.clone();
    assert!(protected.stage(&mut entries).unwrap());
    assert!(matches!(
        protected.load(&heads[0]),
        Ok(Stored::Complete { .. })
    ));
}

#[test]
fn bounds_each_group_at_eight_positions_without_partial_writes() {
    let (_temp, root, id) = created();
    let mut protected = Protected::open(&root, id).unwrap();
    let start = genesis();
    let (nine, _) = run(&start, &(1..=9).collect::<Vec<u64>>());
    let mut entries = nine.clone();
    assert_eq!(protected.stage(&mut entries), Err(Failure::Limit));
    assert_eq!(entries, nine);
    assert_eq!(protected.frames().unwrap(), 0);

    let (eight, heads) = run(&start, &(1..=8).collect::<Vec<u64>>());
    let mut entries = eight.clone();
    assert!(protected.stage(&mut entries).unwrap());
    assert!(entries.is_empty());
    for head in &heads {
        assert!(matches!(protected.load(head), Ok(Stored::Complete { .. })));
    }
}

#[test]
fn open_binds_the_exact_volume_and_mode() {
    let (temp, root, id) = created();
    drop(Protected::open(&root, id).unwrap());
    assert!(matches!(
        Protected::open(&root, StoreId([0; 16])),
        Err(Failure::Corrupt)
    ));

    let scan_root = temp.path().join("scan");
    std::fs::create_dir(&scan_root).unwrap();
    let scan =
        Store::create_with_recovery(scan_root.join(super::DATA), options(), RecoveryMode::Scan)
            .unwrap();
    let scan_id = scan.info().unwrap().store_id;
    drop(scan);
    assert!(matches!(
        Protected::open(&scan_root, scan_id),
        Err(Failure::Corrupt)
    ));

    assert!(Protected::open(&root, id).is_ok());
}
