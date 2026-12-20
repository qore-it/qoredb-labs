use super::{store::Frame, vote_rows};
use crate::order_check::history::waves::expected;
use crate::order_check::ledger::{ballots, put};
use crate::order_check::waves::storage::q69_rows;
use qoredb_goals::{
    canonical::sha256_hex,
    order::{
        Arm,
        wave::{Shape, WIDTH},
    },
};
use serde_json::{Value, json};

const DOMAIN: [u8; 16] = [7; 16];

fn code(verdict: &str) -> &'static str {
    match verdict {
        "Committed" => "C",
        "Exists" => "E",
        "ReadOnly" => "R",
        "Conflict" => "F",
        "Policy" => "P",
        other => panic!("unexpected verdict {other}"),
    }
}

type Event = (String, Option<i64>, String, String);

fn events(rows: &[Value], status: &Value) -> Vec<Event> {
    rows.iter()
        .chain(std::iter::once(status))
        .map(|row| {
            (
                row["entity"].as_str().unwrap().to_owned(),
                None,
                row["operation"]["kind"].as_str().unwrap().to_owned(),
                row["operation"]["payload"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn q69_rows_bind_exact_canonical_payloads_and_arm_dispatch() {
    for shape in [Shape::Guarded, Shape::Reply] {
        let h = expected(DOMAIN, shape).unwrap();
        for run in &h.runs {
            let rows = vote_rows(run, true).unwrap();
            assert_eq!(rows.len(), WIDTH);
            assert_eq!(rows, q69_rows(run).unwrap());
            let complete = vote_rows(run, false).unwrap();
            assert_eq!(complete, ballots(run, Arm::InlineSeal).unwrap());
            for i in 0..WIDTH {
                let canonical = serde_json::to_string(&run.inputs[i]).unwrap();
                let digest = sha256_hex(canonical.as_bytes());
                let payload = rows[i]["operation"]["payload"].as_str().unwrap();
                assert_eq!(
                    payload,
                    format!("Q69:{}:{digest}:{canonical}", code(run.claims[i].1))
                );
                assert_eq!(payload.len() - canonical.len(), 71);
                assert_eq!(
                    rows[i]["entity"],
                    json!(format!("vote/{}", run.heads[i]["digest"].as_str().unwrap()))
                );
                assert_eq!(rows[i]["event_time"], Value::Null);
                assert_eq!(rows[i]["operation"]["kind"], json!("put"));
                assert!(
                    !complete[i]["operation"]["payload"]
                        .as_str()
                        .unwrap()
                        .starts_with("Q69:")
                );
            }
        }
    }
}

#[test]
fn q69_physical_write_accepts_exact_votes_and_typed_status() {
    let h = expected(DOMAIN, Shape::Guarded).unwrap();
    let run = &h.runs[0];
    let rows = q69_rows(run).unwrap();
    let status = put(
        "quorum/v1",
        &json!({"member":0,"term":2,"config":{"domain":DOMAIN},"accepted":null}),
    )
    .unwrap();
    let valid = events(&rows, &status);
    let frame = Frame::synthetic(4, valid.clone());
    frame.check_q69_write(4, &rows, &status).unwrap();
    assert!(frame.check_q69_write(5, &rows, &status).is_err());

    let text = status["operation"]["payload"].as_str().unwrap();
    let pretty =
        serde_json::to_string_pretty(&serde_json::from_str::<Value>(text).unwrap()).unwrap();
    let mut alternate = status.clone();
    alternate["operation"]["payload"] = json!(pretty);
    let mut alternate_events = valid;
    alternate_events.last_mut().unwrap().3 = pretty;
    Frame::synthetic(4, alternate_events)
        .check_q69_write(4, &rows, &alternate)
        .unwrap();

    let typed = ballots(run, Arm::InlineSeal).unwrap();
    let typed_status = put("quorum/v1", &json!({"member":0,"term":2})).unwrap();
    let typed_frame = Frame::synthetic(4, events(&typed, &typed_status));
    assert!(
        typed_frame
            .check_q69_write(4, &typed, &typed_status)
            .is_err()
    );
}

#[test]
fn q69_physical_write_rejects_malformed_rehashed_wrong_or_missing_votes() {
    let h = expected(DOMAIN, Shape::Guarded).unwrap();
    let run = &h.runs[0];
    let rows = q69_rows(run).unwrap();
    let status = put(
        "quorum/v1",
        &json!({"member":0,"term":2,"config":{"domain":DOMAIN},"accepted":null}),
    )
    .unwrap();
    let valid = events(&rows, &status);
    let reject = |candidate: Vec<Event>| {
        assert!(
            Frame::synthetic(4, candidate)
                .check_q69_write(4, &rows, &status)
                .is_err()
        );
    };
    assert!(
        Frame::synthetic(4, valid.clone())
            .check_q69_write(4, &rows, &status)
            .is_ok()
    );

    let payload = valid[0].3.clone();
    let canonical = serde_json::to_string(&run.inputs[0]).unwrap();
    let digest = sha256_hex(canonical.as_bytes());
    let letter = code(run.claims[0].1);

    let mut truncated = valid.clone();
    truncated[0].3.pop().unwrap();
    reject(truncated);
    let mut extended = valid.clone();
    extended[0].3.push(' ');
    reject(extended);
    let mut long_header = valid.clone();
    long_header[0].3.insert(6, 'a');
    reject(long_header);
    let mut short_header = valid.clone();
    short_header[0].3.remove(70);
    reject(short_header);

    let alternate_spelling = canonical.replacen(",", ", ", 1);
    assert_ne!(alternate_spelling, canonical);
    assert_eq!(
        serde_json::from_str::<Value>(&alternate_spelling).unwrap(),
        run.inputs[0]
    );
    let rehashed = format!(
        "Q69:{letter}:{}:{alternate_spelling}",
        sha256_hex(alternate_spelling.as_bytes())
    );
    assert_ne!(rehashed, payload);
    let mut forged = valid.clone();
    forged[0].3 = rehashed;
    reject(forged);

    let wrong = if letter == "C" { "F" } else { "C" };
    let mut wrong_verdict = valid.clone();
    wrong_verdict[0].3 = format!("Q69:{wrong}:{digest}:{canonical}");
    reject(wrong_verdict);
    let mut unknown_verdict = valid.clone();
    unknown_verdict[0].3 = format!("Q69:X:{digest}:{canonical}");
    reject(unknown_verdict);

    let mut missing_vote = valid.clone();
    missing_vote.remove(WIDTH - 1);
    reject(missing_vote);
    let missing_status = valid[..WIDTH].to_vec();
    reject(missing_status);
    let mut extra = valid.clone();
    extra.push(extra.last().unwrap().clone());
    reject(extra);

    let mut swapped = valid.clone();
    swapped.swap(0, 1);
    reject(swapped);
    let mut aliased_key = valid.clone();
    aliased_key[1].0 = aliased_key[0].0.clone();
    reject(aliased_key);
    let mut wrong_key = valid.clone();
    wrong_key[0].0 = format!("vote/{}", "0".repeat(64));
    reject(wrong_key);
    let mut event_time = valid.clone();
    event_time[0].1 = Some(0);
    reject(event_time);
    let mut wrong_kind = valid.clone();
    wrong_kind[0].2 = "delete".into();
    reject(wrong_kind);

    let mut changed_status =
        serde_json::from_str::<Value>(status["operation"]["payload"].as_str().unwrap()).unwrap();
    changed_status["term"] = json!(3);
    let mut bad_status = valid;
    bad_status.last_mut().unwrap().3 = serde_json::to_string(&changed_status).unwrap();
    reject(bad_status);
}
