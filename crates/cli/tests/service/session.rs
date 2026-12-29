//! Line-oriented `qoredb session`: multi-process checkout, restart/retry,
//! subscriptions, search/range guards, input failures and conflict exits.
use crate::harness::*;
use crate::wire::{Client, graceful_shutdown, info_request};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(30);
type Reply = Result<Value, (String, String)>;

fn parse_reply(line: &str) -> Reply {
    let value: Value = serde_json::from_str(line.trim_end()).expect("reply JSON");
    let object = value.as_object().expect("reply object");
    assert_eq!(object.len(), 2, "shape: {value}");
    assert_eq!(object["v"], 1, "v: {value}");
    match (object.get("result"), object.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (None, Some(error)) => {
            let code = error["code"].as_str().filter(|s| !s.is_empty());
            let text = error["message"].as_str().filter(|s| !s.is_empty());
            Err((code.expect("code").into(), text.expect("text").into()))
        }
        _ => panic!("bad reply: {value}"),
    }
}

struct Session(Option<Child>, Option<UnixStream>, BufReader<UnixStream>);

fn spawn(args: &[&str]) -> Session {
    let (stdin_child, stdin) = UnixStream::pair().expect("stdin pair");
    let (out, stdout_child) = UnixStream::pair().expect("stdout pair");
    for stream in [&stdin, &out] {
        stream.set_read_timeout(Some(WAIT)).expect("read timeout");
        stream.set_write_timeout(Some(WAIT)).expect("write timeout");
    }
    let child = Command::new(BIN)
        .args(args)
        .stdin(Stdio::from(OwnedFd::from(stdin_child)))
        .stdout(Stdio::from(OwnedFd::from(stdout_child)))
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn session");
    Session(Some(child), Some(stdin), BufReader::new(out))
}

fn session(socket: &Path) -> Session {
    spawn(&["session", "--socket", socket.to_str().expect("socket")])
}

fn session_for(socket: &Path, id: &str) -> Session {
    let socket = socket.to_str().expect("socket");
    spawn(&["session", "--socket", socket, "--store-id", id])
}

impl Session {
    fn write(&mut self, bytes: &[u8]) {
        self.1
            .as_mut()
            .expect("stdin")
            .write_all(bytes)
            .expect("write");
    }
    fn send(&mut self, requests: &[Value]) {
        let mut bytes = Vec::new();
        for request in requests {
            bytes.extend_from_slice(&serde_json::to_vec(request).expect("encode"));
            bytes.push(b'\n');
        }
        self.write(&bytes);
    }
    fn reply(&mut self) -> Reply {
        let mut line = String::new();
        let read = self.2.read_line(&mut line).expect("read reply");
        assert!(read > 0, "session closed");
        parse_reply(&line)
    }
    fn ok(&mut self, request: Value) -> Value {
        self.send(&[request]);
        self.reply()
            .unwrap_or_else(|(c, m)| panic!("session error {c}: {m}"))
    }
    fn wait_exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + WAIT;
        loop {
            if let Some(s) = self.0.as_mut().unwrap().try_wait().unwrap() {
                self.0 = None;
                return s;
            }
            assert!(Instant::now() < deadline, "exit timeout");
            thread::sleep(Duration::from_millis(5));
        }
    }
    fn finish(mut self) -> (ExitStatus, Vec<Reply>) {
        self.1.take();
        let status = self.wait_exit();
        (status, read_rest(&mut self.2))
    }
    fn terminate(&mut self) {
        self.1.take();
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.terminate();
    }
}

fn read_rest(out: &mut BufReader<UnixStream>) -> Vec<Reply> {
    let mut lines = Vec::new();
    let mut line = String::new();
    while out.read_line(&mut line).expect("drain session output") > 0 {
        lines.push(parse_reply(&line));
        line.clear();
    }
    lines
}

fn expect(session: Session, code: i32) -> Vec<Reply> {
    let (status, lines) = session.finish();
    assert_eq!(status.code(), Some(code), "{lines:?}");
    lines
}

fn expect_early(mut session: Session, code: i32) {
    let status = session.wait_exit();
    let lines = read_rest(&mut session.2);
    assert!(status.code() == Some(code) && lines.is_empty(), "{lines:?}");
}

fn raw_input_error(socket: &Path, bytes: &[u8]) {
    let mut session = session(socket);
    session.write(bytes);
    let lines = expect(session, 2);
    assert!(
        matches!(lines.as_slice(), [Err((code,_))] if code=="input"),
        "{lines:?}"
    );
}

fn u(value: &Value, key: &str) -> u64 {
    value[key].as_u64().expect(key)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().expect(key)
}

fn arr(value: &Value) -> &Vec<Value> {
    value.as_array().expect("array")
}

fn hex_id(value: &Value) -> String {
    let mut hex = String::new();
    for byte in arr(value) {
        hex.push_str(&format!("{:02x}", byte.as_u64().expect("byte")));
    }
    hex
}

fn put(entity: &str, payload: &str) -> Value {
    json!({"entity": entity, "operation": {"kind": "put", "payload": payload}})
}

fn creq(id: &str, mutations: Vec<Value>) -> Value {
    json!({"request_id": id, "mutations": mutations})
}

fn commit(s: &mut Session, id: &str, mutations: Vec<Value>) -> Value {
    s.ok(json!({"op": "commit", "request": creq(id, mutations)}))
}

fn begin(s: &mut Session, id: &str) -> Value {
    s.ok(json!({"op": "begin", "id": id}))
}

fn txw(s: &mut Session, entity: &str, payload: &str) {
    let write = json!({"op": "tx_write", "mutation": put(entity, payload)});
    assert!(s.ok(write) == json!(true));
}

fn pin(s: &mut Session) -> Value {
    s.ok(json!({"op": "pin", "branch": "main"}))
}

fn payload(s: &mut Session, cut: &Value, entity: &str) -> Value {
    let point = json!({"op": "point", "cut": cut, "entity": entity, "selector": "latest"});
    let value = s.ok(point);
    let payload = value.pointer("/operation/payload");
    payload.cloned().unwrap_or(Value::Null)
}

fn stage(s: &mut Session, o: &str) {
    txw(s, "inventory/last-unit", &format!("reserved={o}"));
    txw(s, &format!("orders/{o}"), &format!("order={o}"));
    txw(s, &format!("payments/{o}"), &format!("intent={o}"));
}

fn branch_tx(base: &Value, id: &str, key: &str, value: &str) -> Value {
    let request = creq(id, vec![put(key, value)]);
    json!({"op": "branch_transact", "base": base, "request": request})
}

#[test]
fn independent_sessions_race_checkout_and_keep_one_atomic_order() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let store_id = initial["store_id"].clone();
    let socket = temp.path().join("session.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(60_000));
    let mut seed = session(&socket);
    let seed_write = vec![put("inventory/last-unit", "available=1")];
    let receipt = commit(&mut seed, "seed-inventory", seed_write);
    assert_eq!(u(&receipt, "sequence"), 1);
    let subscribe = json!({"op": "subscribe", "name": "warehouse", "after": 1});
    assert_eq!(u(&seed.ok(subscribe), "started_after"), 1);
    assert!(expect(seed, 0).is_empty());
    let mut a = session_for(&socket, &hex_id(&store_id));
    let mut b = session(&socket);
    let base = begin(&mut a, "checkout-a");
    assert_eq!(begin(&mut b, "checkout-b"), base);
    let point = json!({"op": "tx_point", "entity": "inventory/last-unit", "selector": "latest"});
    let seen = a.ok(point.clone());
    assert_eq!(text(&seen["operation"], "payload"), "available=1");
    let seen = b.ok(point);
    assert_eq!(text(&seen["operation"], "payload"), "available=1");
    stage(&mut a, "order-a");
    stage(&mut b, "order-b");
    let won = a.ok(json!({"op": "tx_commit"}));
    assert_eq!(text(&won, "status"), "committed");
    assert_eq!(u(&won, "sequence"), 2);
    assert!(expect(a, 0).is_empty());
    let lost = b.ok(json!({"op": "tx_commit"}));
    assert_eq!(text(&lost, "status"), "conflict");
    assert_eq!(text(&lost["conflict"], "kind"), "condition");
    assert_eq!(u(&lost, "base"), 1);
    assert!(expect(b, 3).is_empty());
    let mut warehouse = session(&socket);
    let delivery = warehouse.ok(json!({"op": "poll", "name": "warehouse", "wait_ms": 0}));
    let items = arr(&delivery["items"]);
    assert_eq!(items.len(), 1);
    assert_eq!(text(&items[0], "request_id"), "checkout-a");
    let events = arr(&items[0]["events"]);
    assert_eq!(events.len(), 3);
    assert!(expect(warehouse, 0).is_empty());
    let mut verify = session(&socket);
    let cut = pin(&mut verify);
    let inv = payload(&mut verify, &cut, "inventory/last-unit");
    assert_eq!(inv, "reserved=order-a");
    let pay = payload(&mut verify, &cut, "payments/order-a");
    assert_eq!(pay, "intent=order-a");
    assert!(payload(&mut verify, &cut, "orders/order-b").is_null());
    assert!(payload(&mut verify, &cut, "payments/order-b").is_null());
    assert!(expect(verify, 0).is_empty());
    let guard = json!({
        "request_id": "late-order",
        "conditions": [{"kind": "unchanged", "entity": "inventory/last-unit"}],
        "mutations": [put("orders/order-late", "late")]
    });
    let stale = json!({"op": "transact", "base": base, "request": guard});
    let mut race = session(&socket);
    race.send(&[stale, json!({"op": "info"})]);
    let late = race.reply().expect("outcome");
    assert_eq!(text(&late, "status"), "conflict");
    assert_eq!(text(&late, "request_id"), "late-order");
    assert!(expect(race, 3).is_empty());
    let mut lookup = session(&socket);
    let out = lookup.ok(json!({"op": "outcome", "id": "late-order"}));
    assert_eq!(out, late);
    let current = pin(&mut lookup);
    assert!(payload(&mut lookup, &current, "orders/order-late").is_null());
    assert!(expect(lookup, 0).is_empty());
    let mut admin = Client::connect(&socket).expect("admin");
    assert!(graceful_shutdown(&mut admin));
    assert!(server.wait_exit(WAIT).success());
    assert_eq!(u(&status_store(&root), "head"), 2);
}

#[test]
fn restart_retry_subscriber_search_and_empty_range_guard() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let store_id = initial["store_id"].clone();
    let socket = temp.path().join("session.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(60_000));
    let mut seed = session(&socket);
    let mutations = vec![
        put("search/a", "coffee coffee coffee"),
        put("search/b", "coffee tea"),
        put("inventory/last-unit", "available=2"),
    ];
    commit(&mut seed, "seed", mutations);
    let subscribe = json!({"op": "subscribe", "name": "warehouse", "after": 1});
    assert_eq!(u(&seed.ok(subscribe), "started_after"), 1);
    assert!(expect(seed, 0).is_empty());
    let mut planner = session(&socket);
    begin(&mut planner, "payment-intent");
    let read = json!({"op": "tx_point", "entity": "inventory/last-unit", "selector": "latest"});
    let seen = planner.ok(read);
    assert_eq!(text(&seen["operation"], "payload"), "available=2");
    txw(&mut planner, "payments/order-a", "intent=order-a");
    txw(&mut planner, "orders/order-a", "reserved=order-a");
    let plan = planner.ok(json!({"op": "tx_prepare"}));
    assert_eq!(u(&plan["base"], "sequence"), 1);
    assert_eq!(text(&plan["request"], "request_id"), "payment-intent");
    let unchanged = json!([{"kind": "unchanged", "entity": "inventory/last-unit"}]);
    assert_eq!(plan["request"]["conditions"], unchanged);
    assert_eq!(arr(&plan["request"]["mutations"]).len(), 2);
    assert!(expect(planner, 0).is_empty());
    let mut admin = Client::connect(&socket).expect("admin");
    assert!(graceful_shutdown(&mut admin));
    assert!(server.wait_exit(WAIT).success());
    server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(60_000));
    let mut submit = session(&socket);
    let request = json!({"op": "transact", "base": plan["base"], "request": plan["request"]});
    let outcome = submit.ok(request.clone());
    assert_eq!(text(&outcome, "status"), "committed");
    assert_eq!(text(&outcome, "request_id"), "payment-intent");
    assert_eq!(u(&outcome, "base"), 1);
    assert_eq!(u(&outcome, "sequence"), 2);
    assert_eq!(outcome["store_id"], store_id);
    assert_eq!(submit.ok(request), outcome);
    let out = submit.ok(json!({"op": "outcome", "id": "payment-intent"}));
    assert_eq!(out, outcome);
    assert_eq!(u(&submit.ok(info_request()), "head"), 2);
    assert!(expect(submit, 0).is_empty());
    let mut consumer = session(&socket);
    let delivery = consumer.ok(json!({"op": "poll", "name": "warehouse", "wait_ms": 0}));
    let items = arr(&delivery["items"]);
    assert_eq!(items.len(), 1);
    assert_eq!(text(&items[0], "request_id"), "payment-intent");
    let token = text(&delivery, "token").to_string();
    assert!(expect(consumer, 0).is_empty());
    let mut replay = session(&socket);
    let again = replay.ok(json!({"op": "poll", "name": "warehouse", "wait_ms": 0}));
    assert_eq!(again["items"], delivery["items"]);
    assert_eq!(again["token"], token.as_str());
    let acked = replay.ok(json!({"op": "ack", "name": "warehouse", "token": token}));
    assert_eq!(u(&acked, "acknowledged"), 2);
    let drained = replay.ok(json!({"op": "poll", "name": "warehouse", "wait_ms": 0}));
    assert!(drained["items"] == json!([]) && drained["token"].is_null());
    assert!(expect(replay, 0).is_empty());
    let mut ranked = session(&socket);
    begin(&mut ranked, "ranked-read");
    let page = ranked.ok(json!({"op": "tx_search", "text": "coffee"}));
    let hits = arr(&page["items"]);
    assert_eq!(text(&hits[0]["version"], "entity"), "search/a");
    assert_eq!(text(&hits[1]["version"], "entity"), "search/b");
    let lhs = u(&hits[0]["score"], "numerator") * u(&hits[1]["score"], "denominator");
    let rhs = u(&hits[1]["score"], "numerator") * u(&hits[0]["score"], "denominator");
    assert!(lhs > rhs, "higher term frequency ranks first");
    let ro = ranked.ok(json!({"op": "tx_commit"}));
    assert_eq!(text(&ro, "status"), "read_only");
    assert!(ro["sequence"].is_null());
    assert!(expect(ranked, 0).is_empty());
    let mut guard = session(&socket);
    begin(&mut guard, "empty-range-guard");
    let range = json!({
        "op": "tx_range",
        "query": {"start": "guards/a", "end": "guards/z", "selector": "latest"}
    });
    assert_eq!(guard.ok(range)["items"], json!([]));
    txw(&mut guard, "reservations/guard", "pending");
    let mut third = session(&socket);
    let intruder = commit(&mut third, "intruder", vec![put("guards/m", "appeared")]);
    assert_eq!(u(&intruder, "sequence"), 3);
    assert!(expect(third, 0).is_empty());
    let c = guard.ok(json!({"op": "tx_commit"}));
    assert_eq!(text(&c, "status"), "conflict");
    assert_eq!(text(&c, "request_id"), "empty-range-guard");
    assert_eq!(text(&c["conflict"], "kind"), "condition");
    assert!(c["sequence"].is_null());
    assert!(expect(guard, 3).is_empty());
    let mut verify = session(&socket);
    let cut = pin(&mut verify);
    assert!(payload(&mut verify, &cut, "reservations/guard").is_null());
    let value = payload(&mut verify, &cut, "guards/m");
    assert_eq!(value, "appeared");
    assert!(expect(verify, 0).is_empty());
    let mut admin = Client::connect(&socket).expect("admin");
    assert!(graceful_shutdown(&mut admin));
    assert!(server.wait_exit(WAIT).success());
    assert_eq!(u(&status_store(&root), "head"), 3);
}

#[test]
fn session_input_failure_abandonment_and_branch_conflict_contracts() {
    let temp = workspace();
    let (root, initial) = init_store(&temp);
    let store_id = initial["store_id"].clone();
    let socket = temp.path().join("session.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket).idle_ms(60_000));
    let hex = hex_id(&store_id);
    let first = b"01"[usize::from(hex.starts_with('0'))] as char;
    let wrong = format!("{first}{}", &hex[1..]);
    expect_early(session(&temp.path().join("missing.sock")), 1);
    expect_early(session_for(&socket, &wrong), 1);
    let mut good = session_for(&socket, &hex);
    assert_eq!(good.ok(info_request()), initial);
    assert!(expect(good, 0).is_empty());
    let mut bytes = b"not json\n".to_vec();
    let after_bad = json!({"op": "commit", "request": creq("bad", vec![put("leak", "land")])});
    bytes.extend(serde_json::to_vec(&after_bad).unwrap());
    bytes.push(b'\n');
    raw_input_error(&socket, &bytes);
    raw_input_error(&socket, br#"{"op":"info"}"#);
    raw_input_error(&socket, b"{\"op\":\"code_scrub_return\",\"group\":0}\n");
    raw_input_error(&socket, b"{\"op\":\"shutdown\"}\n");
    assert!(server.is_running(), "session must not stop serve");
    let mut big = session(&socket);
    let oversized_body = "a".repeat(9 * 1024 * 1024);
    let request = creq("too-big", vec![put("x", &oversized_body)]);
    let oversized = format!("{}\n", json!({"op": "commit", "request": request}));
    let mut stdin = big.1.take().expect("big stdin");
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(oversized.as_bytes());
    });
    let lines = expect(big, 2);
    assert!(matches!(lines.as_slice(), [Err(_)]), "{lines:?}");
    writer.join().expect("writer");
    let mut alive = session(&socket);
    assert_eq!(u(&alive.ok(info_request()), "head"), 0);
    assert!(expect(alive, 0).is_empty());
    let mut remote = session(&socket);
    assert_eq!(u(&remote.ok(info_request()), "head"), 0);
    remote.send(&[json!({"op": "tx_commit"}), after_bad]);
    let (status, lines) = remote.finish();
    assert_eq!(status.code(), Some(1), "{lines:?}");
    assert!(matches!(lines.as_slice(), [Err(_)]), "{lines:?}");
    let mut abandon = session(&socket);
    begin(&mut abandon, "abandoned");
    txw(&mut abandon, "abandoned/key", "partial");
    let (status, lines) = abandon.finish();
    assert_eq!(status.code(), Some(2), "{lines:?}");
    assert!(lines.is_empty(), "active EOF adds no reply: {lines:?}");
    let mut truncated = session(&socket);
    begin(&mut truncated, "partial-commit");
    txw(&mut truncated, "truncated/key", "partial");
    truncated.write(br#"{"op":"tx_commit"}"#);
    assert!(matches!(expect(truncated,2).as_slice(),[Err((code,_))] if code=="input"));
    let mut killed = session(&socket);
    begin(&mut killed, "killed");
    txw(&mut killed, "killed/key", "partial");
    drop(killed);
    assert!(server.is_running());
    let mut check = session(&socket);
    let cut = pin(&mut check);
    for key in ["abandoned/key", "truncated/key", "killed/key", "leak"] {
        assert!(payload(&mut check, &cut, key).is_null(), "{key} leaked");
    }
    assert_eq!(u(&check.ok(info_request()), "head"), 0);
    assert!(expect(check, 0).is_empty());
    let mut branch = session(&socket);
    let main = pin(&mut branch);
    branch.ok(json!({"op": "fork", "name": "side", "base": main}));
    let side = branch.ok(json!({"op": "pin", "branch": "side"}));
    let first = branch_tx(&side, "side-1", "side/a", "one");
    let won = branch.ok(first);
    assert_eq!(text(&won, "status"), "committed");
    let stale = branch_tx(&side, "side-stale", "side/a", "two");
    branch.send(&[stale, json!({"op": "info"})]);
    let c = branch.reply().expect("branch conflict");
    assert_eq!(text(&c, "status"), "conflict");
    assert_eq!(text(&c, "request_id"), "side-stale");
    assert_eq!(text(&c["conflict"], "kind"), "write");
    assert!(expect(branch, 3).is_empty());
    let mut lookup = session(&socket);
    let found = lookup.ok(json!({"op": "branch_outcome", "branch": "side", "id": "side-stale"}));
    assert_eq!(found, c);
    assert_eq!(u(&lookup.ok(info_request()), "head"), 0);
    assert!(expect(lookup, 0).is_empty());
    let mut admin = Client::connect(&socket).expect("admin");
    assert!(graceful_shutdown(&mut admin));
    assert!(server.wait_exit(WAIT).success());
}
