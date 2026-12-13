use super::{Cell, answers, cluster::Cluster, micros, oracle::Oracle};
use qoredb::handoff::branches::{Action, Edit, Error, Request, Rule, View, Write};
use qoredb::quorum::{Boundary, Command, Failure, Read};
use std::time::Instant;

fn put(key: u8, time: i64, value: &str) -> Write {
    Write {
        key,
        time,
        edit: Edit::Put(value.into()),
    }
}

fn delete(key: u8) -> Write {
    Write {
        key,
        time: 35,
        edit: Edit::Delete("private".into()),
    }
}

fn command(id: u64, base: View, action: Action) -> Command {
    Command {
        actor: base.branch,
        request: Request { id, base, action },
    }
}

fn submit(c: &mut Cluster, model: &mut Oracle, cmd: Command) -> u64 {
    let start = Instant::now();
    let receipt = c.commit(&cmd).unwrap();
    let elapsed = micros(start);
    model.accept(receipt.sequence, &cmd.request);
    elapsed
}

fn write(c: &mut Cluster, model: &mut Oracle, id: u64, branch: u32, action: Action) -> u64 {
    let base = c.view(branch);
    submit(c, model, command(id, base, action))
}

pub(super) fn run(cell: Cell) {
    let start = Instant::now();
    let mut c = Cluster::new(cell.design);
    let initial = c.elect(1).unwrap();
    assert_eq!(initial.slot, 0);
    let mut model = Oracle::new();
    let update = Action::Update;
    for i in 1..=cell.cold {
        let patch = if i % 2 == 0 {
            delete(222)
        } else {
            put(222, 1, "older")
        };
        write(&mut c, &mut model, i, 0, update(vec![patch]));
    }
    let n = cell.cold;
    let mut times = vec![];
    times.push(write(
        &mut c,
        &mut model,
        101,
        0,
        update(vec![put(1, 30, "red"), put(2, 30, "red red ash ash")]),
    ));
    let base = c.view(0);
    times.push(write(
        &mut c,
        &mut model,
        102,
        0,
        update(vec![
            put(1, 40, "blue"),
            put(129, 31, "secret"),
            put(130, 32, "restricted"),
        ]),
    ));
    for b in [1u32, 2] {
        times.push(submit(
            &mut c,
            &mut model,
            command(
                102 + u64::from(b),
                base.clone(),
                Action::Fork { child: b, owner: b },
            ),
        ));
    }
    times.push(write(
        &mut c,
        &mut model,
        105,
        1,
        update(vec![put(140, 50, &["gray"; 14].join(" "))]),
    ));
    let reversed = c.view(1);
    times.push(write(
        &mut c,
        &mut model,
        106,
        2,
        update(vec![delete(1), put(131, 35, "red blue")]),
    ));
    let sibling = c.view(2);
    times.push(write(
        &mut c,
        &mut model,
        107,
        1,
        update(vec![put(2, 5, "blue")]),
    ));
    c.save_projection();
    times.push(write(
        &mut c,
        &mut model,
        108,
        0,
        Action::Policy(Rule::Deny(130, true)),
    ));
    c.isolate_and_roll_back_view();
    times.push(write(
        &mut c,
        &mut model,
        109,
        0,
        Action::Policy(Rule::Erase(129)),
    ));
    let joint = command(
        110,
        c.view(1),
        update(vec![
            put(3, 70, &"q".repeat(768)),
            put(141, 71, &"z".repeat(768)),
        ]),
    );
    assert_eq!(model.through(), n + 9);
    let before = [c.snapshot(0), c.snapshot(1)];
    let barrier = c.interrupt(joint.clone(), cell.boundary);
    let stopped = [c.snapshot(0), c.snapshot(1)];
    for node in &stopped {
        match cell.boundary {
            Boundary::Accepted => {
                assert_eq!(node.head.slot, n + 9);
                assert_eq!(node.pending.as_ref().unwrap().slot, n + 10);
            }
            Boundary::Applied => {
                assert_eq!(node.head.slot, n + 10);
                assert!(node.pending.is_none());
            }
        }
    }
    assert_eq!(stopped[0].head, stopped[1].head);
    assert_eq!(stopped[0].pending, stopped[1].pending);
    let expected = stopped[0]
        .pending
        .as_ref()
        .unwrap_or(&stopped[0].head)
        .clone();
    let lost_error = c.lose(cell.loss);
    assert_eq!(lost_error, Failure::Unavailable);
    let failover = Instant::now();
    c.restart_survivors();
    let boot = [c.snapshot(1), c.snapshot(2)];
    assert_eq!((boot[1].head.policy, boot[1].work.replayed), (n + 8, 1));
    c.mask = 4;
    let isolated = c.elect(2).unwrap_err();
    assert_eq!(isolated, Failure::NoQuorum);
    c.mask = 6;
    let elected = c.elect(3).unwrap();
    let takeover_us = micros(failover);
    let takeover_traffic = c.traffic;
    assert_eq!(elected, expected);
    assert_eq!(elected.policy, n + 9);
    let ready = [c.snapshot(1), c.snapshot(2)];
    for node in &ready {
        assert_eq!(node.head, elected);
        assert!(node.pending.is_none());
        assert!(node.work.copied + node.work.replayed <= 8);
    }
    assert_eq!(
        ready[1].work.copied,
        if cell.boundary == Boundary::Applied {
            2
        } else {
            1
        }
    );
    c.delayed(1, &barrier);
    let retry = c.commit(&joint).unwrap();
    assert_eq!((retry.sequence, retry.events), (n + 10, 2));
    model.accept(retry.sequence, &joint.request);
    let mut wrong = joint.clone();
    wrong.request.action = update(vec![put(3, 70, "different")]);
    let mismatch = c.commit(&wrong).unwrap_err();
    assert_eq!(mismatch, Failure::Rejected(Error::Mismatch));
    let next = command(
        111,
        c.view(2),
        update(vec![Write {
            key: 1,
            time: 60,
            edit: Edit::Restore("red blue".into()),
        }]),
    );
    c.mask = 2;
    let minority_read = c.read(2, Read::View(2, None)).unwrap_err();
    let minority_write = c.commit(&next).unwrap_err();
    assert_eq!([minority_read, minority_write], [Failure::NoQuorum; 2]);
    c.mask = 6;
    assert_eq!(c.view(2).cut.through, n + 10);
    times.push(submit(&mut c, &mut model, next));
    let healthy_traffic = c.traffic;
    c.read_traffic = Default::default();
    let query_start = Instant::now();
    let checks = answers::check(&mut c, &model, &reversed, &sibling);
    let query_us = micros(query_start);
    let traffic = c.read_traffic;
    let prior = c.view(1);
    let survivors = [c.snapshot(1), c.snapshot(2)];
    assert_eq!(survivors[0].head, survivors[1].head);
    let (replacement, repair_us) = c.repair();
    assert_eq!(replacement.head, survivors[0].head);
    let repaired = [c.snapshot(0), c.snapshot(2)];
    assert!(
        repaired
            .iter()
            .all(|s| s.head == replacement.head && s.pending.is_none())
    );
    assert_eq!(c.view(1), prior);
    c.delayed(0, &barrier);
    let retried = c.commit(&joint).unwrap();
    assert_eq!(retried, retry);
    times.push(write(
        &mut c,
        &mut model,
        112,
        0,
        update(vec![put(4, 80, "final"), put(142, 80, "pair")]),
    ));
    c.read_traffic = Default::default();
    let post_start = Instant::now();
    let post = answers::check(&mut c, &model, &reversed, &sibling);
    let post_us = micros(post_start);
    let post_traffic = c.read_traffic;
    let final_pair = [c.snapshot(0), c.snapshot(2)];
    assert_eq!(final_pair[0].head, final_pair[1].head);
    assert_eq!(final_pair[0].head.slot, n + 12);
    assert_eq!(model.through(), n + 12);
    let max_write = *times.iter().max().unwrap();
    let pass = takeover_us <= 2_000_000
        && repair_us <= 15_000_000
        && replacement.bytes <= 256 * 1024 * 1024
        && max_write <= 250_000;
    println!(
        "quorum-case {}",
        serde_json::json!({
            "cell":cell,"before":before,"phase":barrier.phase,"interrupted_traffic":barrier.traffic,
            "stopped":stopped,"boot":boot,"takeover_us":takeover_us,"takeover_traffic":takeover_traffic,
            "ready":ready,"retry":retry,"healthy_traffic":healthy_traffic,
            "checks":checks,"survivors":survivors,"replacement":replacement,
            "repaired":repaired,"queries":[traffic,post_traffic],"query_us":[query_us,post_us],
            "refusals":[lost_error,isolated,mismatch,minority_read,minority_write],
            "repair_us":repair_us,"retried":retried,"post":post,"final_pair":final_pair,
            "max_write":max_write,"ack_us":times,"pass":pass,"wall_us":micros(start),
        })
    );
}
