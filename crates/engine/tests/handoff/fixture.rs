use qoredb::handoff::owner::Refusal;
use qoredb::handoff::{Boundary, Change, Fault, Group, Guard, Intent, Pin, Row};

use super::processes::{Client, Cluster, Command};
use super::{Config, Sample, since};

fn put(key: u8, time: i64, text: &str) -> Change {
    Change {
        key,
        time,
        value: Some(text.into()),
    }
}

fn plain(id: u64, changes: Vec<Change>) -> Intent {
    Intent {
        id,
        guard: None,
        changes,
    }
}

fn claim(pin: Pin, start: u8, offset: u8) -> Intent {
    let choice = if offset == 0 { "red" } else { "blue" };
    Intent {
        id: 101 + u64::from(offset) * 4,
        guard: Some(Guard {
            pin,
            pointer: 128,
            start,
        }),
        changes: vec![put(start + offset, 40, choice), put(130, 40, choice)],
    }
}

fn choose(client: &Client, offset: u8) -> Intent {
    let pin = client.pin();
    let pointer = client.read(&pin, 128, None).unwrap();
    let start = pointer.change.value.unwrap().parse::<u8>().unwrap();
    assert_eq!(start, 10);
    for target in start..start + 2 {
        assert_eq!(client.read(&pin, target, None), None);
    }
    claim(pin, start, offset)
}

pub(super) fn timed(i: u64) -> Vec<Intent> {
    let value = format!("value-{i:02}");
    let other = if i == 0 {
        put(1, 10, "late")
    } else {
        put(170 + i as u8, 70, &value)
    };
    vec![
        plain(1000 + 2 * i, vec![put(160, 60 + i as i64, &value)]),
        plain(1001 + 2 * i, vec![other]),
    ]
}

pub(super) fn expected(number: u64, first: u64, items: Vec<Intent>) -> Group {
    Group {
        first,
        number,
        items,
    }
}

fn submit_group(client: &Client, token: &Pin, tag: &str, want: Group) -> Sample {
    let group = client.submit(tag, token, &want.items);
    let ack_us = since(client.origin);
    assert_eq!(group, want);
    Sample { ack_us, group }
}

pub(super) fn race(cluster: &mut Cluster, c: Config) -> (Pin, Vec<Sample>) {
    let client = cluster.client.clone();
    let token = client.pin();
    for i in 1..=c.cold {
        let item = plain(i, vec![put(190, i as i64, &format!("cold-{i}"))]);
        submit_group(&client, &token, "cold", expected(i, i, vec![item]));
    }
    let n = c.cold + 1;
    let seed = plain(100, vec![put(1, 30, "base"), put(128, 30, "10")]);
    let first = submit_group(&client, &token, "seed", expected(n, n, vec![seed]));
    let pin = client.pin();
    assert_eq!((pin.group, pin.through, pin.epoch), (n, n, 1));
    let (winner, rival) = std::thread::scope(|scope| {
        let other = scope.spawn(|| choose(&client, 1));
        (choose(&client, 0), other.join().unwrap())
    });
    assert_eq!(winner, claim(pin.clone(), 10, 0));
    assert_eq!(rival, claim(pin.clone(), 10, 1));
    let pair = vec![winner, plain(102, vec![put(131, 40, "same-batch")])];
    let proposed = || Command::Submit(pin.clone(), pair.clone());
    let before = cluster.interrupt(proposed(), Boundary::Prepared);
    assert_eq!(before, pin);
    assert_eq!(client.read(&before, 10, None), None);
    assert_eq!(client.read(&before, 130, None), None);
    assert_eq!(
        client
            .send("no_partial", Command::Replay(n + 1))
            .unwrap_err(),
        Fault::Invalid
    );
    let after = cluster.interrupt(proposed(), Boundary::Closed);
    assert_eq!((after.group, after.through, after.epoch), (n + 1, n + 2, 1));
    let second = submit_group(
        &client,
        &pin,
        "lost_ack",
        expected(n + 1, n + 1, pair.clone()),
    );
    assert_eq!(client.replay(n + 1), second.group);
    assert_eq!(client.pin(), after);
    let mut changed = pair;
    changed[1].changes[0].value = Some("wrong".into());
    assert_eq!(
        client
            .send("wrong_retry", Command::Submit(pin.clone(), changed))
            .unwrap_err(),
        Fault::Mismatch
    );
    let compete = || Command::Submit(pin.clone(), vec![rival.clone()]);
    assert_eq!(
        client.send("occupied", compete()).unwrap_err(),
        Fault::Conflict
    );
    assert_eq!(client.pin(), after);
    let delete = plain(
        103,
        [10, 130]
            .map(|key| Change {
                key,
                time: 50,
                value: None,
            })
            .to_vec(),
    );
    let third = submit_group(
        &client,
        &after,
        "delete",
        expected(n + 2, n + 3, vec![delete]),
    );
    let current = client.pin();
    assert_eq!(
        client.send("phantom", compete()).unwrap_err(),
        Fault::Conflict
    );
    for (ordinal, key) in [10, 130].into_iter().enumerate() {
        let tombstone = client.read(&current, key, None).unwrap();
        assert_eq!(
            (
                tombstone.position,
                tombstone.ordinal,
                tombstone.change.value
            ),
            (n + 3, ordinal, None)
        );
    }
    let mut wrong = current.clone();
    wrong.commitment = after.commitment.clone();
    assert_eq!(
        client
            .send("foreign_pin", Command::Get(wrong, 10, None))
            .unwrap_err(),
        Fault::Scope
    );
    cluster.stop_b();
    assert_eq!(
        client.send("missing", Command::Replay(n + 1)).unwrap_err(),
        Fault::Unavailable
    );
    assert_eq!(
        client
            .send(
                "blocked",
                Command::Submit(
                    current.clone(),
                    vec![plain(200, vec![put(140, 5, "absent")])]
                )
            )
            .unwrap_err(),
        Fault::Unavailable
    );
    assert_eq!(client.pin(), current);
    let fourth = submit_group(
        &client,
        &current,
        "independent",
        expected(n + 3, n + 4, vec![plain(104, vec![put(5, 55, "solo")])]),
    );
    assert_eq!(client.replay(n + 3), fourth.group);
    cluster.restart_b();
    assert_eq!(client.replay(n + 1), second.group);
    assert_eq!(client.read(&current, 140, None), None);
    (pin, vec![first, second, third, fourth])
}

pub(super) fn check_moved(client: &Client, pin: &Pin) {
    let base = Row {
        position: pin.through,
        ordinal: 0,
        change: put(1, 30, "base"),
    };
    let late = Row {
        position: pin.through + 6,
        ordinal: 0,
        change: put(1, 10, "late"),
    };
    let current = client.pin();
    assert_eq!(current.epoch, 2);
    assert_eq!(client.read(pin, 1, None), Some(base.clone()));
    assert_eq!(client.read(pin, 1, Some(20)), None);
    assert_eq!(client.read(&current, 1, None), Some(late.clone()));
    assert_eq!(client.read(&current, 1, Some(20)), Some(late));
    assert_eq!(client.read(&current, 1, Some(35)), Some(base));
}

pub(super) fn final_checks(cluster: &mut Cluster, pin: &Pin) {
    check_moved(&cluster.client, pin);
    let current = cluster.client.pin();
    assert_eq!(
        (current.group, current.through),
        (pin.group + 19, pin.through + 36)
    );
    assert_eq!(
        cluster
            .client
            .send("foreign_map", Command::ForeignMap(current.group))
            .unwrap_err(),
        Fault::Corrupt
    );
    assert_eq!(cluster.client.replay(current.group).items, timed(15));
    let old = cluster.client.replay(pin.group + 1);
    assert_eq!(
        cluster.client.submit("moved_retry", &current, &old.items),
        old
    );
    assert_eq!(
        cluster
            .client
            .send("stale", Command::Submit(pin.clone(), timed(16)))
            .unwrap_err(),
        Fault::Scope
    );
    assert_eq!(cluster.return_a(), Err(Refusal::Stale));
    assert_eq!(cluster.client.pin(), current);
}
