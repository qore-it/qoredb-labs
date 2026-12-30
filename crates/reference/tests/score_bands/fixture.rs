use qoredb::{CommitRequest, Mutation, Operation, PageLimits, Receipt, Store, Transaction};
use std::fs;
use std::path::Path;

pub const PREFIX_END: u64 = 3;
pub const INITIAL_HEAD: u64 = 65;

fn put(entity: &str, time: i64, text: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Put {
            payload: text.into(),
        },
    }
}

fn delete(entity: &str, time: i64) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Delete {
            reason: "private".into(),
        },
    }
}

fn restore(entity: &str, time: i64, text: &str) -> Mutation {
    Mutation {
        entity: entity.into(),
        event_time: Some(time),
        operation: Operation::Restore {
            payload: text.into(),
        },
    }
}

fn request(sequence: u64, mutations: Vec<Mutation>) -> CommitRequest {
    CommitRequest {
        request_id: format!("score-bands/{sequence:03}"),
        mutations,
    }
}

pub fn initial_requests() -> Vec<CommitRequest> {
    let mut requests = vec![
        request(
            1,
            vec![
                put("keep/nonterm", 1, "one"),
                put("keep/two", 1, "one one"),
                put("edit/red", 1, "red"),
                put("tomb/red", 1, "red"),
                put("restore/red", 1, "red"),
                put("empty/red", 1, "red"),
                put("tie/a", 1, "red"),
                put("tie/b", 1, "red"),
                put("conj/both", 1, "alpha beta red"),
                put("conj/alpha", 1, "alpha"),
                put("conj/beta", 1, "beta"),
                put("conj/edit", 1, "alpha beta"),
                put("select/zephyr", 1, "zephyr"),
            ],
        ),
        request(2, vec![put("pre/amber", 2, "amber")]),
        request(3, vec![put("pre/amber2", 3, "amber amber")]),
        request(
            4,
            vec![
                put("x/nonmatch", 4, "two three four"),
                put("edit/red", 4, "blue"),
                delete("tomb/red", 4),
                delete("restore/red", 4),
                put("empty/red", 4, ""),
                put("conj/edit", 4, "beta"),
            ],
        ),
        request(
            5,
            vec![
                restore("restore/red", 5, "red restored"),
                put("select/one", 5, "zephyr"),
            ],
        ),
        request(6, vec![put("tie/c", 6, "red")]),
    ];
    for sequence in 7..=42 {
        requests.push(request(
            sequence,
            vec![put(&format!("bulk/{sequence:03}"), sequence as i64, "red")],
        ));
    }
    for (index, sequence) in (43..=INITIAL_HEAD).enumerate() {
        let length = index + 2;
        let mut text = String::from("adv");
        for _ in 1..length {
            text.push_str(" filler");
        }
        requests.push(request(
            sequence,
            vec![put(&format!("adv/{sequence:03}"), sequence as i64, &text)],
        ));
    }
    requests
}

pub fn late_request() -> CommitRequest {
    request(
        66,
        vec![
            put("late/red", 66, "red"),
            put("late/non", 66, "late unrelated"),
        ],
    )
}

pub fn cross_tie_requests() -> Vec<CommitRequest> {
    vec![request(
        1,
        vec![
            put("z/a", 1, "red"),
            put("z/b", 1, "red red x"),
            put("z/fill", 1, "a b c d e"),
        ],
    )]
}

pub fn commit_all(store: &mut Store, requests: &[CommitRequest]) -> Vec<Receipt> {
    let mut receipts = Vec::with_capacity(requests.len());
    for (index, request) in requests.iter().enumerate() {
        let receipt = store.commit(request).unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
        receipts.push(receipt);
    }
    receipts
}

pub fn read_feed(store: &Store, cut: qoredb::Cut) -> Vec<Transaction> {
    let mut after = 0;
    let mut out = Vec::new();
    loop {
        let page = store
            .feed(
                cut,
                after,
                PageLimits {
                    rows: 16,
                    ..PageLimits::default()
                },
            )
            .unwrap();
        out.extend(page.items);
        match page.next {
            Some(next) => {
                assert!(next > after);
                after = next;
            }
            None => break,
        }
    }
    out
}

pub fn copy_tree(source: &Path, target: &Path) {
    fs::create_dir_all(target).unwrap();
    for entry in fs::read_dir(source).unwrap() {
        let entry = entry.unwrap();
        let destination = target.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_tree(&entry.path(), &destination);
        } else {
            fs::copy(entry.path(), destination).unwrap();
        }
    }
}
