use super::*;
use crate::StoreId;
use crate::handoff::Pin;
use crate::handoff::branches::Rule;
use crate::handoff::branches::{Action, Edit, Request, View, Write};

mod faults;
mod rules;

fn voter(name: &str) -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path().join(name);
    std::fs::create_dir(&root).expect("voter root");
    (tmp, root)
}

fn head() -> Head {
    Head {
        slot: 4,
        digest: digest("prior"),
        policy: 7,
    }
}

fn view() -> View {
    View {
        branch: 3,
        policy: 1,
        cut: Pin {
            domain: StoreId([9; 16]),
            epoch: 1,
            group: 2,
            through: 5,
            checkpoint: 6,
            commitment: digest("cut"),
        },
    }
}

fn command(id: u64, action: Action) -> Command {
    Command {
        actor: 2,
        request: Request {
            id,
            base: view(),
            action,
        },
    }
}

fn update(id: u64, writes: &[(u8, &str)]) -> Command {
    let writes = writes
        .iter()
        .map(|(key, text)| Write {
            key: *key,
            time: 10,
            edit: Edit::Put((*text).to_owned()),
        })
        .collect();
    command(id, Action::Update(writes))
}

/// Keys on both sides: lane L gets one write, lane R gets two.
fn mixed(id: u64) -> Command {
    update(id, &[(9, "alpha"), (200, "bravo"), (130, "charlie")])
}

fn after(prior: &Head, command: &Command) -> Head {
    prior.advance(command).expect("advance")
}

fn stage(bodies: &Bodies, prior: &Head, command: &Command) -> (Stored, Work) {
    let mut work = Work::default();
    let stored = bodies.stage(prior, command, &mut work).expect("stage");
    (stored, work)
}

fn resolve(bodies: &Bodies, prior: &Head, command: &Command, stored: &Stored) -> Result<Command> {
    bodies.resolve(prior, &after(prior, command), stored, &mut Work::default())
}

fn ledger(stored: &Stored) -> String {
    encode(stored).expect("encode")
}

fn reference(text: &str, count: u32) -> Ref {
    Ref {
        key: digest(text),
        count,
    }
}

fn body_text(root: &std::path::Path, lane: usize, key: &str) -> String {
    let mut owner = Owner::open(&root.join(["l", "r"][lane])).expect("owner");
    owner
        .handle(Call::Get {
            key: key.to_owned(),
        })
        .expect("body")
}

/// A voter whose two lane stores already hold the given objects.
fn forge(name: &str, texts: [&str; 2]) -> (tempfile::TempDir, std::path::PathBuf) {
    let (tmp, root) = voter(name);
    for (lane, text) in ["l", "r"].into_iter().zip(texts) {
        let mut owner = Owner::create(&root.join(lane)).expect("owner");
        if !text.is_empty() {
            assert_eq!(
                owner.handle(Call::Put {
                    epoch: 1,
                    objects: vec![text.to_owned()],
                }),
                Ok(String::new())
            );
        }
    }
    (tmp, root)
}

#[test]
fn complete_keeps_the_whole_command_in_the_ledger() {
    let (_tmp, root) = voter("complete");
    let bodies = Bodies::create(&root, Design::Complete).expect("bodies");
    assert!(
        !root.join("l").exists() && !root.join("r").exists(),
        "no separate bodies"
    );
    let prior = head();
    let command = mixed(1);
    let (stored, work) = stage(&bodies, &prior, &command);
    assert_eq!(work.staged, 0);
    assert_eq!(work.body_bytes, 0);
    let Stored::Complete {
        prior: bound,
        command: kept,
    } = &stored
    else {
        panic!("complete arm");
    };
    assert_eq!(bound, &prior);
    assert_eq!(kept, &command);
    assert!(ledger(&stored).contains("alpha"));
    assert_eq!(
        resolve(&bodies, &prior, &command, &stored).expect("resolve"),
        command
    );
}

#[test]
fn detached_reassembles_exactly_after_reopen() {
    let (_tmp, root) = voter("detached");
    let prior = head();
    let command = mixed(11);
    let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
    let (stored, work) = stage(&bodies, &prior, &command);
    assert_eq!(work.staged, 2, "one part per affected lane");
    assert!(work.body_bytes > 0);
    let Stored::Detached(record) = &stored else {
        panic!("detached arm")
    };
    assert_eq!(record.prior, prior);
    assert_eq!(record.id, 11);
    assert_eq!(record.actor, 2);
    assert_eq!(record.base, view());
    assert!(record.lanes.iter().all(Option::is_some));
    let text = ledger(&stored);
    for value in ["alpha", "bravo", "charlie"] {
        assert!(!text.contains(value), "value bytes stay out of the ledger");
    }
    drop(bodies);
    let bodies = Bodies::open(&root, Design::Detached).expect("reopen");
    let accepted = after(&prior, &command);
    let mut work = Work::default();
    let first = bodies
        .resolve(&prior, &accepted, &stored, &mut work)
        .expect("resolve");
    assert_eq!(first, command);
    assert_eq!(work.fetched, 2, "one object per lane");
    let second = bodies
        .resolve(&prior, &accepted, &stored, &mut Work::default())
        .expect("resolve");
    assert_eq!(
        encode(&first).expect("encode"),
        encode(&second).expect("encode")
    );
    let one = update(15, &[(9, "left")]);
    let (stored, _) = stage(&bodies, &prior, &one);
    let Stored::Detached(record) = &stored else {
        panic!("detached arm")
    };
    assert!(record.lanes[0].is_some() && record.lanes[1].is_none());
    assert_eq!(
        resolve(&bodies, &prior, &one, &stored).expect("resolve"),
        one
    );
}

#[test]
fn participant_reassembles_with_replicated_evidence() {
    let (_tmp, root) = voter("participant");
    let prior = head();
    let command = mixed(31);
    let bodies = Bodies::create(&root, Design::Participant).expect("bodies");
    let (stored, work) = stage(&bodies, &prior, &command);
    assert_eq!(work.staged, 2);
    let Stored::Participant(record) = &stored else {
        panic!("participant arm")
    };
    assert_eq!(record.prior, prior);
    assert_eq!(record.total, 3);
    let text = ledger(&stored);
    for value in ["alpha", "bravo", "charlie"] {
        assert!(!text.contains(value), "the ledger holds only references");
    }
    let accepted = after(&prior, &command);
    let mut work = Work::default();
    let first = bodies
        .resolve(&prior, &accepted, &stored, &mut work)
        .expect("resolve");
    assert_eq!(first, command);
    assert_eq!(work.fetched, 2);
    let solo = update(35, &[(200, "right")]);
    let (single, _) = stage(&bodies, &prior, &solo);
    let Stored::Participant(solo_record) = &single else {
        panic!("participant arm")
    };
    assert!(solo_record.lanes[0].is_none() && solo_record.lanes[1].is_some());
    assert_eq!(
        resolve(&bodies, &prior, &solo, &single).expect("resolve"),
        solo
    );
    let keys: Vec<String> = record
        .lanes
        .iter()
        .flatten()
        .map(|part| part.key.clone())
        .collect();
    drop(bodies);

    let bodies = Bodies::open(&root, Design::Participant).expect("reopen");
    assert_eq!(
        bodies
            .resolve(&prior, &accepted, &stored, &mut Work::default())
            .expect("resolve"),
        command
    );
    drop(bodies);

    let tickets: Vec<Ticket> = keys
        .iter()
        .enumerate()
        .map(|(lane, key)| serde_json::from_str(&body_text(&root, lane, key)).expect("ticket"))
        .collect();
    assert_eq!(tickets.len(), 2);
    for ticket in &tickets {
        assert_eq!(ticket.id, 31);
        assert_eq!(ticket.actor, 2);
        assert_eq!(ticket.slot, prior.slot + 1);
        assert_eq!(ticket.base, view());
    }
    assert_eq!(tickets[0].count, 1);
    assert_eq!(tickets[1].count, 2);
    let mut ords: Vec<u32> = Vec::new();
    for ticket in &tickets {
        match &ticket.body {
            Body::Writes(entries) => ords.extend(entries.iter().map(|entry| entry.ord)),
            Body::Control(_) => panic!("write ticket"),
        }
    }
    ords.sort_unstable();
    assert_eq!(ords, vec![0, 1, 2]);
}

#[test]
fn controls_stage_on_the_right_lane_only() {
    let controls = [
        command(21, Action::Fork { child: 7, owner: 3 }),
        command(22, Action::Policy(Rule::Block(7, true))),
    ];
    for control in controls {
        let prior = head();
        let (_tmp, root) = voter("control-detached");
        let bodies = Bodies::create(&root, Design::Detached).expect("bodies");
        let (stored, work) = stage(&bodies, &prior, &control);
        assert_eq!(work.staged, 0, "controls carry no value bytes");
        let Stored::Detached(record) = &stored else {
            panic!("detached arm")
        };
        assert!(record.lanes.iter().all(Option::is_none));
        assert_eq!(
            resolve(&bodies, &prior, &control, &stored).expect("resolve"),
            control
        );
        drop(bodies);

        let (_other, root) = voter("control-participant");
        let bodies = Bodies::create(&root, Design::Participant).expect("bodies");
        let (stored, work) = stage(&bodies, &prior, &control);
        assert_eq!(work.staged, 1, "one control ticket on the right lane");
        let Stored::Participant(record) = &stored else {
            panic!("participant arm")
        };
        assert_eq!(record.total, 0);
        assert!(record.lanes[0].is_none() && record.lanes[1].is_some());
        assert_eq!(
            resolve(&bodies, &prior, &control, &stored).expect("resolve"),
            control
        );
        let key = record.lanes[1].as_ref().expect("ticket").key.clone();
        let slot = prior.slot + 1;
        drop(bodies);
        let ticket: Ticket = serde_json::from_str(&body_text(&root, 1, &key)).expect("ticket");
        assert_eq!(ticket.id, control.request.id);
        assert_eq!(ticket.actor, 2);
        assert_eq!(ticket.slot, slot);
        assert_eq!(ticket.base, view());
        assert_eq!(ticket.count, 0);
        match ticket.body {
            Body::Control(action) => assert_eq!(action, control.request.action),
            Body::Writes(_) => panic!("control ticket carries writes"),
        }
    }
}

#[test]
fn delete_and_restore_values_survive_both_arms() {
    for design in [Design::Detached, Design::Participant] {
        let (_tmp, root) = voter("values");
        let prior = head();
        let command = command(
            71,
            Action::Update(vec![
                Write {
                    key: 9,
                    time: 1,
                    edit: Edit::Put("kept".to_owned()),
                },
                Write {
                    key: 200,
                    time: 2,
                    edit: Edit::Delete("gone".to_owned()),
                },
                Write {
                    key: 130,
                    time: 3,
                    edit: Edit::Restore("back".to_owned()),
                },
            ]),
        );
        let bodies = Bodies::create(&root, design).expect("bodies");
        let (stored, work) = stage(&bodies, &prior, &command);
        assert_eq!(work.staged, 2);
        let text = ledger(&stored);
        for value in ["kept", "gone", "back"] {
            assert!(!text.contains(value), "value bytes stay out of the ledger");
        }
        let resolved = resolve(&bodies, &prior, &command, &stored).expect("resolve");
        assert_eq!(resolved, command);
        let Action::Update(writes) = &resolved.request.action else {
            panic!("update")
        };
        assert!(matches!(&writes[1].edit, Edit::Delete(reason) if reason == "gone"));
        assert!(matches!(&writes[2].edit, Edit::Restore(value) if value == "back"));
        drop(bodies);
        let bodies = Bodies::open(&root, design).expect("reopen");
        assert_eq!(
            resolve(&bodies, &prior, &command, &stored).expect("resolve"),
            command
        );
    }
}

#[test]
fn delete_only_command_round_trips() {
    for design in [Design::Detached, Design::Participant] {
        let (_tmp, root) = voter("tombstone");
        let prior = head();
        let command = command(
            72,
            Action::Update(vec![Write {
                key: 200,
                time: 4,
                edit: Edit::Delete("reason".to_owned()),
            }]),
        );
        let bodies = Bodies::create(&root, design).expect("bodies");
        let (stored, work) = stage(&bodies, &prior, &command);
        assert_eq!(work.staged, 1);
        assert_eq!(
            resolve(&bodies, &prior, &command, &stored).expect("resolve"),
            command
        );
        assert!(!ledger(&stored).contains("reason"));
        let key = match &stored {
            Stored::Detached(record) => record.lanes[1].as_ref().expect("right").key.clone(),
            Stored::Participant(record) => record.lanes[1].as_ref().expect("right").key.clone(),
            Stored::Complete { .. } | Stored::Staged { .. } => panic!("arm"),
        };
        drop(bodies);
        assert!(
            body_text(&root, 1, &key).contains("reason"),
            "the deletion payload lives in the immutable part"
        );
    }
}
