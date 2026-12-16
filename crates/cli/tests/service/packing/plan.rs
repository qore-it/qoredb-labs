//! Planned and adaptive seal-time placement: the `packing_plan` report, its
//! observation accounting, and the demand-weighted choice between two close
//! versions of one key.

use super::*;

use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PLAN_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "through",
    "mode",
    "capacity",
    "observations",
    "resident",
    "evicted",
    "batches",
    "transactions",
    "candidates",
    "selected",
    "candidate_reads",
    "selected_reads",
    "independent_bytes",
    "output_bytes",
    "saved_bytes",
    "greedy_saved_bytes",
    "optimal_saved_bytes",
    "read_cost_bytes",
    "penalty_units",
    "score_units",
];

/// Every plan counter; `head` and `through` are positions, not work.
const PLAN_COUNTERS: &[&str] = &[
    "capacity",
    "observations",
    "resident",
    "evicted",
    "batches",
    "transactions",
    "candidates",
    "selected",
    "candidate_reads",
    "selected_reads",
    "independent_bytes",
    "output_bytes",
    "saved_bytes",
    "greedy_saved_bytes",
    "optimal_saved_bytes",
    "read_cost_bytes",
    "penalty_units",
    "score_units",
];

fn plan_spec(root: &Path, socket: &Path, mode: &str) -> ServeSpec {
    let mut spec = ServeSpec::new(root, socket).partition(3, 3, 1);
    spec.extra.push("--compact-frames".into());
    spec.extra.push("--frame-packing".into());
    spec.extra.push(mode.into());
    spec
}

fn assert_plan_report(report: &Value, mode: &str) {
    let fields = report
        .as_object()
        .unwrap_or_else(|| panic!("plan is not an object: {report}"));
    assert_eq!(
        fields.len(),
        PLAN_FIELDS.len(),
        "plan report must carry the 22 documented fields: {report}"
    );
    for field in PLAN_FIELDS {
        assert!(
            report.get(*field).is_some(),
            "plan report misses {field}: {report}"
        );
    }
    assert!(report["store_id"].is_array(), "{report}");
    assert!(report["head"].as_u64().is_some(), "{report}");
    assert!(report["through"].as_u64().is_some(), "{report}");
    assert_eq!(report["mode"], json!(mode), "{report}");
    for counter in PLAN_COUNTERS {
        assert!(
            report[*counter].as_u64().is_some(),
            "{counter} is not a count: {report}"
        );
    }
}

fn assert_plan_zero(report: &Value) {
    for counter in PLAN_COUNTERS {
        assert_eq!(
            report[*counter],
            json!(0),
            "{counter} is not zero: {report}"
        );
    }
}

fn assert_plan_saving(report: &Value) {
    let independent = report["independent_bytes"].as_u64().expect("independent");
    let output = report["output_bytes"].as_u64().expect("output");
    let saved = report["saved_bytes"].as_u64().expect("saved");
    let optimal = report["optimal_saved_bytes"].as_u64().expect("optimal");
    let greedy = report["greedy_saved_bytes"].as_u64().expect("greedy");
    assert!(
        independent >= output,
        "a plan cannot store more than the independent winner: {report}"
    );
    assert_eq!(
        saved,
        independent - output,
        "plan saved bytes are the independent/output difference: {report}"
    );
    assert!(
        optimal > 0 && optimal <= independent,
        "the optimal saving is bounded by the independent winner: {report}"
    );
    assert!(
        saved <= optimal,
        "a selected plan cannot beat the optimum: {report}"
    );
    assert!(
        saved.saturating_mul(8) >= optimal.saturating_mul(7),
        "the plan must keep at least 7/8 of the maximum saving: {report}"
    );
    assert!(
        greedy <= optimal,
        "the greedy saving is bounded by the optimum: {report}"
    );
}

fn wait_plan(client: &mut Client, through: u64, mode: &str, selected: bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let plan = client.ok(json!({"op": "packing_plan"}));
        let settled = plan["through"].as_u64() == Some(through)
            && plan["mode"] == json!(mode)
            && (!selected || plan["selected"].as_u64().unwrap_or(0) >= 1);
        if settled {
            assert_plan_report(&plan, mode);
            return plan;
        }
        assert!(
            Instant::now() < deadline,
            "packing plan did not settle through {through}: {plan}"
        );
        thread::sleep(Duration::from_millis(5));
    }
}

/// Change the trailing `count` bytes of `base` so the result is a near copy
/// that differs only at the stated tail.
pub(crate) fn tweak_tail(base: &str, count: usize) -> String {
    let mut bytes = base.as_bytes().to_vec();
    let start = bytes.len() - count;
    for (index, slot) in bytes[start..].iter_mut().enumerate() {
        *slot = b'!' + ((*slot - b'!' + 1 + index as u8) % 94);
    }
    String::from_utf8(bytes).expect("ascii payload")
}

fn commit_versions(client: &mut Client) -> (String, String, String) {
    let first = entropy(9_100, 3072);
    let middle = tweak_tail(&first, 16);
    let latest = tweak_tail(&middle, 120);
    for (index, payload) in [&first, &middle, &latest].into_iter().enumerate() {
        let tx = index as u64 + 1;
        let receipt = client.ok(commit(
            &format!("plan-{tx}"),
            vec![put_at("doc", (tx * 10) as i64, payload)],
        ));
        assert_eq!(receipt["sequence"], json!(tx), "{receipt}");
    }
    (first, middle, latest)
}

fn add_fillers(client: &mut Client) {
    for index in 1..=3u64 {
        let receipt = client.ok(commit(
            &format!("filler-{index}"),
            vec![put(&format!("filler-{index}"), "filler")],
        ));
        assert_eq!(receipt["sequence"], json!(3 + index), "{receipt}");
    }
}

/// Successful main-branch point hits on the middle version while it is the
/// only sealed-range target of demand.
fn observe_middle(client: &mut Client, middle: &str) {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    for _ in 0..16 {
        let version = client.ok(json!({
            "op": "point",
            "cut": cut,
            "entity": "doc",
            "selector": "exact:2:0",
        }));
        assert_eq!(version["operation"]["payload"], json!(middle), "{version}");
    }
}

fn read_exact(client: &mut Client, transaction: u64, expected: &str) {
    let cut = client.ok(json!({"op": "pin", "branch": "main"}));
    let version = client.ok(json!({
        "op": "point",
        "cut": cut,
        "entity": "doc",
        "selector": format!("exact:{transaction}:0"),
    }));
    assert_eq!(
        version["operation"]["payload"],
        json!(expected),
        "{version}"
    );
}

#[test]
fn plan_is_zero_without_a_planned_or_adaptive_policy() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("plan-off.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &socket));
    assert_ready_mode(&server.ready, "off");
    let mut client = Client::connect(&socket).expect("connect");
    let off = client.ok(json!({"op": "packing_plan"}));
    assert_plan_report(&off, "off");
    assert_plan_zero(&off);
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    for mode in ["independent", "temporal"] {
        let root = temp.path().join(format!("plan-{mode}"));
        let info = create_store(&root);
        assert_eq!(info["head"], json!(0));
        let socket = temp.path().join(format!("plan-{mode}.sock"));
        let spec = plan_spec(&root, &socket, mode);
        let mut server = Server::start(&spec);
        assert_ready_mode(&server.ready, mode);
        let mut client = Client::connect(&socket).expect("connect");
        let (_, middle, _) = commit_versions(&mut client);
        add_fillers(&mut client);
        wait_partitions(&mut client, 3);
        let packing = wait_packing(&mut client, 3, mode, mode == "temporal");
        assert_classification(&packing);
        let plan = wait_plan(&mut client, 3, mode, false);
        assert_plan_zero(&plan);
        read_exact(&mut client, 2, &middle);
        assert!(graceful_shutdown(&mut client));
        assert!(server.wait_exit(Duration::from_secs(10)).success());
    }
}

#[test]
fn planned_keeps_the_largest_saving_without_demand() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("plan-planned.sock");
    let spec = plan_spec(&root, &socket, "planned");
    let mut server = Server::start(&spec);
    assert_ready_mode(&server.ready, "planned");

    let mut client = Client::connect(&socket).expect("connect");
    let (_first, middle, latest) = commit_versions(&mut client);
    add_fillers(&mut client);
    wait_partitions(&mut client, 3);
    let packing = wait_packing(&mut client, 3, "planned", true);
    assert_classification(&packing);
    assert!(
        packing["temporal"].as_u64().unwrap_or(0) >= 1,
        "planned placement must install at least one reference: {packing}"
    );

    let plan = wait_plan(&mut client, 3, "planned", true);
    assert_eq!(plan["capacity"], json!(0), "{plan}");
    assert_eq!(plan["observations"], json!(0), "{plan}");
    assert_eq!(plan["candidate_reads"], json!(0), "{plan}");
    assert_eq!(plan["selected_reads"], json!(0), "{plan}");
    assert!(
        plan["candidates"].as_u64().unwrap_or(0) >= 2,
        "the three-version chain has two candidate edges: {plan}"
    );
    assert_eq!(plan["selected"], json!(1), "{plan}");
    assert_plan_saving(&plan);
    assert_eq!(
        plan["saved_bytes"], plan["optimal_saved_bytes"],
        "a size-only plan selects the maximum saving: {plan}"
    );

    read_exact(&mut client, 2, &middle);
    assert_eq!(live_payload(&mut client, "doc"), json!(latest));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    let mut expected = BTreeMap::new();
    expected.insert("doc".to_string(), latest.clone());
    assert_cli_reads(&root, &expected, "planned read");

    // The durable packed layout is readable without the policy flag.
    let plain_socket = temp.path().join("plan-plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    assert_ready_mode(&server.ready, "off");
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    assert_plan_zero(&client.ok(json!({"op": "packing_plan"})));
    let reopened = client.ok(json!({"op": "packing"}));
    assert_packing_report(&reopened, "off");
    assert_eq!(reopened["packed_layout"], json!(true), "{reopened}");
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
    assert_eq!(
        point_payload(&root, "doc", "planned plain point"),
        json!(latest),
        "the original compact payload is retained"
    );
}

#[test]
fn adaptive_keeps_the_read_middle_independent_and_selects_the_latest_edge() {
    let temp = workspace();
    let (root, _) = init_store(&temp);
    let socket = temp.path().join("plan-adaptive.sock");
    let spec = plan_spec(&root, &socket, "adaptive");
    let mut server = Server::start(&spec);
    assert_ready_mode(&server.ready, "adaptive");

    let mut client = Client::connect(&socket).expect("connect");
    let (_, middle, latest) = commit_versions(&mut client);
    observe_middle(&mut client, &middle);
    add_fillers(&mut client);
    wait_partitions(&mut client, 3);
    let packing = wait_packing(&mut client, 3, "adaptive", true);
    assert_classification(&packing);
    assert!(
        packing["temporal"].as_u64().unwrap_or(0) >= 1,
        "adaptive placement must install at least one reference: {packing}"
    );

    let plan = wait_plan(&mut client, 3, "adaptive", true);
    assert_eq!(plan["capacity"], json!(4096), "{plan}");
    assert_eq!(plan["observations"], json!(16), "{plan}");
    assert!(
        plan["resident"].as_u64().unwrap_or(0) <= 4096,
        "resident observations stay within capacity: {plan}"
    );
    assert!(
        plan["evicted"].as_u64().unwrap_or(0) == 0,
        "sixteen observations fit the adaptive capacity: {plan}"
    );
    assert!(
        plan["candidates"].as_u64().unwrap_or(0) >= 2,
        "the three-version chain has two candidate edges: {plan}"
    );
    assert_eq!(plan["selected"], json!(1), "{plan}");
    // Only the hot middle can contribute reads: 16 candidate reads with 0 on
    // the selected edge proves the chosen target is the unread latest version,
    // so the middle stays independent.
    assert_eq!(
        plan["candidate_reads"],
        json!(16),
        "both candidates count the 16 middle hits: {plan}"
    );
    assert_eq!(
        plan["selected_reads"],
        json!(0),
        "the selected latest edge has no recorded reads: {plan}"
    );
    assert_plan_saving(&plan);

    // The operator `request` command parses and relays the same RPC.
    let request_file = temp.path().join("packing-plan.json");
    std::fs::write(&request_file, br#"{"op":"packing_plan"}"#).expect("write request");
    let output = run_cli(&[
        "request",
        request_file.to_str().expect("utf-8 request"),
        "--socket",
        socket.to_str().expect("utf-8 socket"),
    ]);
    assert_success(&output, "request packing_plan");
    let relayed = stdout_json(&output);
    assert_plan_report(&relayed, "adaptive");
    assert_eq!(relayed["candidate_reads"], json!(16), "{relayed}");
    assert_eq!(relayed["selected_reads"], json!(0), "{relayed}");

    read_exact(&mut client, 2, &middle);
    assert_eq!(live_payload(&mut client, "doc"), json!(latest));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());

    let mut expected = BTreeMap::new();
    expected.insert("doc".to_string(), latest.clone());
    assert_cli_reads(&root, &expected, "adaptive read");

    let plain_socket = temp.path().join("plan-adaptive-plain.sock");
    let mut server = Server::start(&ServeSpec::new(&root, &plain_socket));
    let mut client = Client::connect(&plain_socket).expect("connect plain");
    assert_plan_zero(&client.ok(json!({"op": "packing_plan"})));
    assert!(graceful_shutdown(&mut client));
    assert!(server.wait_exit(Duration::from_secs(10)).success());
}
