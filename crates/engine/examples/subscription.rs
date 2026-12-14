//! A slow consumer can disconnect without holding the database writer.
use qoredb::{CommitRequest, Mutation, Operation, PageLimits, Store, StoreOptions};
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path().join("orders");
    let mut store = Store::create(&root, StoreOptions::default())?;
    store.subscribe("shipping", 0)?;
    let consumer = store.subscriber("shipping")?;
    let worker =
        std::thread::spawn(move || consumer.wait(PageLimits::default(), Duration::from_secs(10)));
    store.commit(&CommitRequest {
        request_id: "ship-42".into(),
        mutations: ["order/42", "shipment/42"]
            .map(|key| Mutation {
                entity: key.into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "in transit".into(),
                },
            })
            .into(),
    })?;
    let page = worker.join().map_err(|_| "consumer stopped")??;
    let transaction = page.items.first().ok_or("subscription timed out")?;
    let [order, shipment] = transaction.events.as_slice() else {
        return Err("incomplete shipment transaction".into());
    };
    println!(
        "Received {} together with {} at position {}",
        order.entity, shipment.entity, page.through
    );
    drop(store);

    let store = Store::open(&root, StoreOptions::default())?;
    let resumed = store.subscriber("shipping")?;
    let retried = resumed.poll(PageLimits::default())?;
    assert_eq!(retried, page);
    println!("Reopened before ACK: same transaction and token");
    let status = resumed.ack(retried.token.as_deref().ok_or("missing delivery")?)?;
    println!(
        "Acknowledged through {}; lag {}",
        status.acknowledged, status.lag
    );
    Ok(())
}
