//! Run against a disposable store owned by `qoredb serve`.
use qoredb::service::{Client, PreparedTransaction};
use qoredb::{Mutation, Operation, PageLimits, Selector, TransactionStatus};
use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("pass the server's socket path")?;
    let mut editor = Client::connect(&path)?;
    let mut observer = Client::connect(&path)?;
    let mut tx = editor.begin_transaction("example/claim")?;
    let base = tx.base();
    if tx.point("seat/15", Selector::Latest)?.is_some() {
        tx.abort()?;
        return Err("seat already claimed; use a fresh example store".into());
    }
    tx.write(Mutation {
        entity: "seat/15".into(),
        event_time: Some(42),
        operation: Operation::Put {
            payload: "reserved".into(),
        },
    })?;
    let intent: PreparedTransaction = tx.prepare()?;
    let before = observer.pin("main", None)?;
    assert_eq!(base.sequence, before.sequence);
    assert!(
        observer
            .point(&before, "seat/15", Selector::Latest)?
            .is_none()
    );
    let outcome = intent.commit(&mut editor)?;
    assert_eq!(outcome.status, TransactionStatus::Committed);
    let mut reconnected = editor.reconnect(&path)?;
    assert_eq!(intent.commit(&mut reconnected)?, outcome);
    let after = observer.pin("main", None)?;
    let read = observer
        .point(&after, "seat/15", Selector::Latest)?
        .ok_or("missing claim")?;
    assert_eq!(read.version.operation.payload(), Some("reserved"));
    assert!(
        observer
            .point(&before, "seat/15", Selector::Latest)?
            .is_none()
    );
    let feed = observer.feed(&after, before.sequence, PageLimits::default())?;
    assert_eq!(feed.items.len(), 1);
    println!(
        "Claimed seat/15 at position {}. Exact retry, one feed transaction.",
        after.sequence
    );
    Ok(())
}
