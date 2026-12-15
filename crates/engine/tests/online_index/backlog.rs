use super::*;

use std::sync::mpsc;
use std::time::Duration;

#[test]
fn eager_backlog_accepts_grouped_writes_and_resumes_after_reopen() {
    let dir = temp();
    let root = dir.path().join("data");
    seed(&root, 40, &[3, 9]);
    let socket = dir.path().join("db.sock");
    let mut server = Running::managed(&root, &socket, MaintenanceMode::Eager, 1, 60_000, 8);
    let mut client = server.client();

    // No pause precedes the first batch: rows=1 covers exactly one transaction.
    let partial = wait_for(&mut client, WAIT, |status| {
        status
            .text
            .is_some_and(|text| text.through >= 1 && !text.complete && text.through < status.head)
    });
    assert_eq!(partial.options.mode, MaintenanceMode::Eager);
    assert_eq!(partial.options.rows, 1);
    assert_eq!(partial.text.expect("text index").through, 1);
    assert_eq!(partial.text_batches, 1);
    assert_batch_bounds(&partial, 1);

    let mut clients: Vec<Client> = (0..4).map(|_| server.client()).collect();
    let (ready, staged) = mpsc::channel();
    let mut permits = Vec::new();
    let mut workers = Vec::new();
    for (i, mut worker) in clients.drain(..).enumerate() {
        let ready = ready.clone();
        let (permit, wait) = mpsc::channel();
        permits.push(permit);
        workers.push(thread::spawn(move || {
            ready.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            worker
                .commit(&request(
                    format!("grouped/{i}"),
                    put(&format!("late/{i}"), "target late", 100 + i as i64),
                ))
                .unwrap()
                .sequence
        }));
    }
    for _ in 0..4 {
        staged.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    for permit in permits {
        permit.send(()).unwrap();
    }
    let mut sequences: Vec<u64> = workers.into_iter().map(|w| w.join().unwrap()).collect();
    sequences.sort_unstable();
    assert_eq!(sequences, [41, 42, 43, 44]);
    assert_eq!(client.info().unwrap().head, 44);
    let paused = client.maintenance().unwrap();
    assert_eq!(paused.text.unwrap().through, 1);
    assert_eq!(paused.text_batches, 1);

    let cut = client.pin("main", None).unwrap();
    let backlog_page = client
        .search(
            &cut,
            "target",
            &SearchOptions {
                rows: 1,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(backlog_page.path, SearchPath::Scan);
    assert!(
        backlog_page
            .items
            .iter()
            .any(|hit| hit.version.version.entity.starts_with("late/"))
    );
    drop(client);
    server.stop();

    let mut server = Running::managed(&root, &socket, MaintenanceMode::Auto, 16, 1, 8);
    let mut client = server.client();
    let ready = wait_complete(&mut client, 44);
    assert_eq!(ready.head, 44);
    assert!(!ready.text_pending);
    assert_batch_bounds(&ready, 16);
    let cut = client.pin("main", None).unwrap();
    assert_same_answer(
        &mut client,
        &cut,
        "target",
        SearchSelector::One(Selector::Latest),
    );
    server.stop();
}
