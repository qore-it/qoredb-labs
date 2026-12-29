//! Exercise the same inputs an operator can run by hand, including restore.
use crate::harness::*;
use serde_json::Value;
use std::{path::Path, time::Duration};

fn command(args: &[&str]) -> Value {
    let output = run_cli(args);
    assert_success(&output, args[0]);
    stdout_json(&output)
}

fn step(server: &Server, name: &str, exit: i32) -> Vec<Value> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/one-sale")
        .join(name);
    let output = run_cli(&[
        "session",
        file.to_str().unwrap(),
        "--socket",
        server.socket.to_str().unwrap(),
    ]);
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| {
            let mut response: Value = serde_json::from_str(line).unwrap();
            assert_eq!(response["v"], 1);
            assert!(response.get("result").is_some() && response.get("error").is_none());
            response["result"].take()
        })
        .collect();
    assert_eq!(
        results.len(),
        std::fs::read_to_string(file).unwrap().lines().count()
    );
    results
}

fn stop(server: &mut Server) {
    assert_eq!(
        command(&["stop", "--socket", server.socket.to_str().unwrap()])["shutdown_requested"],
        true
    );
    assert!(server.wait_exit(Duration::from_secs(15)).success());
}

#[test]
fn one_sale_survives_restore() {
    let temp = workspace();
    let (root, info) = init_store(&temp);
    let socket = temp.path().join("shop.sock");
    let src = root.to_str().unwrap();
    command(&["index", src]);
    let mut host = Server::start(&ServeSpec::new(&root, &socket));

    let stock = step(&host, "01-stock.ndjson", 0);
    assert_eq!(stock[3]["sequence"], 1);
    assert_eq!(stock[4]["acknowledged"], 1);
    println!("Inventory: one unit of SKU 42. Warehouse subscribed at 1.");
    let order = step(&host, "02-checkout.ndjson", 0).pop().unwrap();
    assert_eq!(order["sequence"], 2);
    assert_eq!(order["events"], 3);
    println!(
        "Checkout 101: reserved the unit, recorded the order and payment intent together at 2."
    );
    let loser = step(&host, "03-competing-checkout.ndjson", 3)
        .pop()
        .unwrap();
    assert_eq!(loser["status"], "conflict");
    assert_eq!(loser["checked_through"], 2);
    assert_eq!(loser["sequence"], Value::Null);
    println!("Checkout 102: conflict. No second order or payment.");
    let paid = step(&host, "04-finance.ndjson", 0).pop().unwrap();
    assert_eq!(paid["sequence"], 3);
    assert_eq!(paid["events"], 3);
    println!("Finance: simulated confirmation, paid order and dispatch job at 3.");
    let warehouse = step(&host, "05-warehouse.ndjson", 0);
    let pending = &warehouse[0];
    assert_eq!(pending["after"], 1);
    assert_eq!(pending["through"], 3);
    assert!(pending["token"].is_string());
    let transactions = pending["items"].as_array().unwrap();
    assert_eq!(transactions.len(), 2);
    for (row, id) in transactions
        .iter()
        .zip(["checkout/101", "finance/confirmed-101"])
    {
        assert_eq!(row["request_id"], id);
        assert_eq!(row["events"].as_array().unwrap().len(), 3);
    }
    assert_eq!(warehouse[2]["items"][0]["entity"], "dispatch/101");
    let packed = warehouse.last().unwrap();
    assert_eq!(packed["sequence"], 4);
    assert_eq!(packed["events"], 3);
    println!("Warehouse: packed order 101 at 4. Stopping before acknowledging the feed.");
    stop(&mut host);

    let package = temp.path().join("package");
    let dest = temp.path().join("restored");
    let pkg = package.to_str().unwrap();
    let dst = dest.to_str().unwrap();
    let audit = command(&["release-audit", src]);
    assert_eq!(audit["store_id"], info["store_id"]);
    assert_eq!(audit["events"], 10);
    assert_eq!(audit["head"], 4);
    let backup = command(&["backup", src, pkg]);
    assert_eq!(command(&["verify", pkg]), backup);
    assert_eq!(command(&["restore", pkg, dst]), backup);
    assert_eq!(command(&["release-audit", dst]), audit);
    let mut restored = Server::start(&ServeSpec::new(&dest, &socket));
    let checks = step(&restored, "06-reconcile.ndjson", 0);
    assert_eq!(checks[0], order);
    assert_eq!(checks[1], loser);
    assert_eq!(&checks[2], packed);
    assert_eq!(checks[4]["operation"]["payload"], "sold to order 101");
    assert_eq!(checks[5]["operation"]["payload"], "order 101 fulfilled");
    assert_eq!(
        checks[6]["operation"]["payload"],
        "test confirmation 101 GBP 1200 minor units"
    );
    assert!(checks[7].is_null() && checks[8].is_null());
    assert_eq!(checks[9]["path"], "index");
    assert_eq!(checks[9]["total_hits"], 1);
    assert_eq!(checks[9]["items"][0]["version"]["entity"], "dispatch/101");
    assert_eq!(checks[10]["operation"]["payload"], "one available");
    assert_eq!(&checks[12], pending);
    let mut client = crate::wire::Client::connect(&socket).unwrap();
    let ack =
        client.ok(serde_json::json!({"op":"ack","name":"warehouse","token":pending["token"]}));
    assert_eq!(ack["acknowledged"], 3);
    let next = client.ok(serde_json::json!({"op":"poll","name":"warehouse"}));
    assert_eq!(next["items"][0]["request_id"], "warehouse/pack-101");
    assert_eq!(next["through"], 4);
    let caught_up =
        client.ok(serde_json::json!({"op":"ack","name":"warehouse","token":next["token"]}));
    assert_eq!(caught_up["lag"], 0);
    drop(client);
    stop(&mut restored);
    println!(
        "Restored: 4 transactions, 10 events, same feed digest, one sale. Redelivery reconciled; lag zero."
    );
}
