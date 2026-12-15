//! The service wire protocol: persistent Unix stream, one 4-byte big-endian
//! length followed by UTF-8 JSON per request and reply. No initial hello.

#[cfg(test)]
use std::io::{Read, Write};
#[cfg(test)]
use std::os::unix::net::UnixStream;
use std::time::Duration;

use qoredb_goals::GoalError;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
mod wire;
pub use wire::Connection;

pub(crate) const VERSION: u64 = 1;
pub(crate) const MAX_REQUEST_BYTES: usize = 9 * 1024 * 1024;
pub(crate) const MAX_RESPONSE_BYTES: usize = 40 * 1024 * 1024;
pub(crate) const OP_TIMEOUT: Duration = Duration::from_secs(30);
pub(crate) const PAGE_ROWS: usize = 64;
pub(crate) const PAGE_BYTES: usize = 8 * 1024 * 1024;
pub(crate) const PAGE_EXAMINED: usize = 256;
/// The engine's bound on decoded transaction frames per branch read.
pub(crate) const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StoreId(pub [u8; 16]);

impl StoreId {
    pub fn hex(self) -> String {
        let mut out = String::with_capacity(32);
        for byte in self.0 {
            use std::fmt::Write as _;
            let _ = write!(out, "{byte:02x}");
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct StoreInfo {
    pub store_id: StoreId,
    pub head: u64,
    pub events: u64,
    pub logical_payload_bytes: u64,
    pub stored_frame_bytes: u64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ReadyLine {
    pub ready: bool,
    pub v: u64,
    pub store_id: StoreId,
    pub serial: bool,
    pub max_clients: usize,
    pub group_size: Option<usize>,
    pub maintenance: Option<Maintenance>,
    pub partition: Option<Partition>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Maintenance {
    pub mode: String,
    pub rows: usize,
    pub interval_ms: u64,
}

/// Online sealing of consecutive main frame ranges while commits continue.
#[derive(Clone, Debug, Deserialize, Serialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Partition {
    pub rows: usize,
    pub hot_rows: u64,
    pub interval_ms: u64,
}

pub fn parse_ready(text: &str) -> Result<ReadyLine, GoalError> {
    let line: ReadyLine = serde_json::from_str(text)
        .map_err(|error| GoalError::Invalid(format!("readiness line is not valid: {error}")))?;
    if !line.ready || line.v != VERSION {
        return Err(GoalError::Invalid(
            "readiness line must report ready true and version 1".into(),
        ));
    }
    Ok(line)
}

#[derive(Clone, Debug, Serialize)]
pub struct CommitRequest {
    pub request_id: String,
    pub mutations: Vec<Mutation>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Mutation {
    pub entity: String,
    pub event_time: Option<i64>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Operation {
    Put { payload: String },
    Delete { reason: String },
    Restore { payload: String },
}

impl Operation {
    pub fn payload(&self) -> Option<&str> {
        match self {
            Self::Put { payload } | Self::Restore { payload } => Some(payload),
            Self::Delete { .. } => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
pub struct Receipt {
    pub store_id: StoreId,
    pub sequence: u64,
    pub events: u16,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct BranchCut {
    pub store_id: StoreId,
    pub branch: String,
    pub branch_id: StoreId,
    pub sequence: u64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct VersionId {
    pub transaction: u64,
    pub ordinal: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Version {
    pub id: VersionId,
    pub entity: String,
    pub event_time: Option<i64>,
    pub predecessor: Option<VersionId>,
    pub prior_live: Option<VersionId>,
    pub operation: Operation,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BranchVersion {
    pub origin: String,
    pub origin_id: StoreId,
    pub predecessor_origin: Option<String>,
    pub prior_live_origin: Option<String>,
    #[serde(flatten)]
    pub version: Version,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct BranchOrder {
    pub main: u64,
    pub serial: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BranchTransaction {
    pub store_id: StoreId,
    pub origin: String,
    pub origin_id: StoreId,
    pub order: BranchOrder,
    pub sequence: u64,
    pub request_id: String,
    pub events: Vec<BranchVersion>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct BranchPage {
    pub cut: BranchCut,
    pub items: Vec<BranchTransaction>,
    pub next: Option<u64>,
    pub examined: usize,
    pub decoded_bytes: usize,
}

impl Connection {
    pub fn info(&mut self) -> Result<StoreInfo, GoalError> {
        self.typed(json!({"op": "info"}), "info")
    }

    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt, GoalError> {
        self.typed(json!({"op": "commit", "request": request}), "commit")
    }

    pub fn pin(&mut self, at: Option<u64>) -> Result<BranchCut, GoalError> {
        self.typed(json!({"op": "pin", "branch": "main", "at": at}), "pin")
    }

    pub fn point(
        &mut self,
        cut: &BranchCut,
        entity: &str,
    ) -> Result<Option<BranchVersion>, GoalError> {
        self.typed(
            json!({"op": "point", "cut": cut, "entity": entity, "selector": "latest"}),
            "point",
        )
    }

    pub fn feed(&mut self, cut: &BranchCut, after: u64) -> Result<BranchPage, GoalError> {
        self.typed(
            json!({
                "op": "feed",
                "cut": cut,
                "after": after,
                "limits": {
                    "rows": PAGE_ROWS,
                    "bytes": PAGE_BYTES,
                    "examined": PAGE_EXAMINED,
                }
            }),
            "feed",
        )
    }

    pub fn shutdown(&mut self) -> Result<bool, GoalError> {
        self.typed(json!({"op": "shutdown"}), "shutdown")
    }

    fn typed<T: DeserializeOwned>(&mut self, request: Value, op: &str) -> Result<T, GoalError> {
        let value = self.call(request)?;
        serde_json::from_value(value)
            .map_err(|error| GoalError::Invalid(format!("{op} result is not valid: {error}")))
    }
}

fn decode_reply(value: Value) -> Result<Value, GoalError> {
    let object = value
        .as_object()
        .ok_or_else(|| GoalError::Invalid("reply is not a JSON object".into()))?;
    if object.len() != 2 || object.get("v").and_then(Value::as_u64) != Some(VERSION) {
        return Err(GoalError::Invalid("reply version is not 1".into()));
    }
    match (object.get("result"), object.get("error")) {
        (Some(result), None) => Ok(result.clone()),
        (None, Some(error)) => {
            let code = error.get("code").and_then(Value::as_str).unwrap_or("");
            let message = error.get("message").and_then(Value::as_str).unwrap_or("");
            Err(GoalError::Invalid(format!(
                "service error {code}: {message}"
            )))
        }
        _ => Err(GoalError::Invalid(
            "reply must carry exactly one of result or error".into(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(text: &str) -> Vec<u8> {
        let body = text.as_bytes();
        let mut bytes = (body.len() as u32).to_be_bytes().to_vec();
        bytes.extend_from_slice(body);
        bytes
    }

    fn reply(mut stream: UnixStream, body: &'static str) -> std::thread::JoinHandle<Value> {
        std::thread::spawn(move || {
            let mut header = [0u8; 4];
            stream.read_exact(&mut header).expect("request header");
            let mut request = vec![0u8; u32::from_be_bytes(header) as usize];
            stream.read_exact(&mut request).expect("request body");
            stream.write_all(&frame(body)).expect("reply write");
            serde_json::from_slice(&request).expect("request JSON")
        })
    }

    #[test]
    fn commit_request_matches_the_documented_envelope() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let handle = reply(
            server,
            r#"{"v":1,"result":{"store_id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],"sequence":7,"events":1}}"#,
        );
        let mut connection = Connection::from_stream(client).expect("connection");
        let request = CommitRequest {
            request_id: "r1".into(),
            mutations: vec![Mutation {
                entity: "a".into(),
                event_time: None,
                operation: Operation::Put {
                    payload: "value".into(),
                },
            }],
        };
        let receipt = connection.commit(&request).expect("receipt");
        let sent = handle.join().expect("server thread");
        assert_eq!(sent["v"], json!(1));
        assert_eq!(sent["request"]["op"], json!("commit"));
        assert_eq!(
            sent["request"]["request"]["mutations"][0]["operation"]["kind"],
            json!("put")
        );
        assert_eq!(
            sent["request"]["request"]["mutations"][0]["event_time"],
            json!(null)
        );
        assert_eq!(receipt.sequence, 7);
        assert_eq!(receipt.events, 1);
        assert_eq!(receipt.store_id.hex(), "0102030405060708090a0b0c0d0e0f10");
    }

    #[test]
    fn pin_sends_a_null_at_for_the_current_head() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let handle = reply(
            server,
            r#"{"v":1,"result":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"branch":"main","branch_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"sequence":3}}"#,
        );
        let mut connection = Connection::from_stream(client).expect("connection");
        let cut = connection.pin(None).expect("cut");
        let sent = handle.join().expect("server thread");
        assert_eq!(sent["request"]["branch"], json!("main"));
        assert_eq!(sent["request"]["at"], json!(null));
        assert_eq!(cut.sequence, 3);
    }

    #[test]
    fn point_null_and_shutdown_true_decode() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let handle = reply(server, r#"{"v":1,"result":null}"#);
        let mut connection = Connection::from_stream(client).expect("connection");
        let cut = BranchCut {
            store_id: StoreId([0; 16]),
            branch: "main".into(),
            branch_id: StoreId([0; 16]),
            sequence: 0,
        };
        assert!(connection.point(&cut, "a").expect("point").is_none());
        let sent = handle.join().expect("server thread");
        assert_eq!(sent["request"]["selector"], json!("latest"));

        let (client, server) = UnixStream::pair().expect("socket pair");
        let handle = reply(server, r#"{"v":1,"result":true}"#);
        let mut connection = Connection::from_stream(client).expect("connection");
        assert!(connection.shutdown().expect("shutdown"));
        assert_eq!(
            handle.join().expect("server thread")["request"]["op"],
            json!("shutdown")
        );
    }

    #[test]
    fn feed_uses_the_required_limits_and_decodes_a_page() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let handle = reply(
            server,
            r#"{"v":1,"result":{"cut":{"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"branch":"main","branch_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"sequence":0},"items":[],"next":null,"examined":0,"decoded_bytes":0}}"#,
        );
        let mut connection = Connection::from_stream(client).expect("connection");
        let page = connection
            .feed(
                &BranchCut {
                    store_id: StoreId([0; 16]),
                    branch: "main".into(),
                    branch_id: StoreId([0; 16]),
                    sequence: 0,
                },
                0,
            )
            .expect("page");
        let sent = handle.join().expect("server thread");
        assert_eq!(sent["request"]["limits"]["rows"], json!(PAGE_ROWS));
        assert_eq!(sent["request"]["limits"]["bytes"], json!(PAGE_BYTES));
        assert_eq!(sent["request"]["limits"]["examined"], json!(PAGE_EXAMINED));
        assert_eq!(sent["request"]["after"], json!(0));
        assert!(page.items.is_empty());
        assert!(page.next.is_none());
    }

    #[test]
    fn service_errors_are_propagated_with_code_and_message() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        let _handle = reply(
            server,
            r#"{"v":1,"error":{"code":"invalid_request","message":"bad cut"}}"#,
        );
        let mut connection = Connection::from_stream(client).expect("connection");
        let error = connection.info().expect_err("error");
        let text = error.to_string();
        assert!(text.contains("invalid_request"), "{text}");
        assert!(text.contains("bad cut"), "{text}");
    }

    #[test]
    fn malformed_replies_are_rejected() {
        for body in [
            r#"{"v":2,"result":null}"#,
            r#"{"v":1,"result":null,"error":{"code":"x","message":"y"}}"#,
            r#"{"v":1}"#,
            r#"{"v":1,"truncated":"#,
            r#"{"v":1,"result":null} trailing"#,
        ] {
            let (client, server) = UnixStream::pair().expect("socket pair");
            let _handle = reply(server, body);
            let mut connection = Connection::from_stream(client).expect("connection");
            assert!(connection.info().is_err(), "body {body} must be rejected");
        }
    }

    #[test]
    fn readiness_requires_ready_and_version_one() {
        let ready = parse_ready(
            r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"socket":"x","serial":false,"max_clients":4}"#,
        )
        .expect("readiness");
        assert_eq!(ready.store_id.hex(), "00000000000000000000000000000001");
        assert!(
            parse_ready(r#"{"ready":false,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#)
                .is_err()
        );
        assert!(
            parse_ready(r#"{"ready":true,"v":2,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#)
                .is_err()
        );
        assert!(parse_ready(r#"{"ready":true}"#).is_err());
        assert!(parse_ready("").is_err());
    }

    #[test]
    fn readiness_reports_partition_options_and_accepts_older_lines() {
        let line = parse_ready(
            r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,1],"serial":false,"max_clients":4,"partition":{"rows":3,"hot_rows":6,"interval_ms":2}}"#,
        )
        .expect("readiness");
        assert_eq!(
            line.partition,
            Some(Partition {
                rows: 3,
                hot_rows: 6,
                interval_ms: 2
            })
        );
        let older = parse_ready(
            r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,2],"serial":false,"max_clients":4}"#,
        )
        .expect("older readiness");
        assert!(older.partition.is_none());
        let disabled = parse_ready(
            r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,3],"serial":false,"max_clients":4,"partition":null}"#,
        )
        .expect("disabled readiness");
        assert!(disabled.partition.is_none());
        assert!(
            parse_ready(
                r#"{"ready":true,"v":1,"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],"serial":false,"max_clients":4,"partition":{"rows":"3","hot_rows":6,"interval_ms":2}}"#
            )
            .is_err()
        );
    }
    #[test]
    fn partition_options_use_the_documented_flat_shape() {
        let partition = Partition {
            rows: 8,
            hot_rows: 128,
            interval_ms: 25,
        };
        assert_eq!(
            serde_json::to_value(&partition).expect("json"),
            json!({"rows": 8, "hot_rows": 128, "interval_ms": 25})
        );
        assert!(
            serde_json::from_value::<Partition>(
                json!({"rows": 8, "hot_rows": 128, "interval_ms": 25, "mode": "auto"})
            )
            .is_err()
        );
    }

    #[test]
    fn oversized_reply_headers_are_rejected_before_allocation() {
        let (client, server) = UnixStream::pair().expect("socket pair");
        std::thread::spawn(move || {
            let mut header = [0u8; 4];
            let mut sink = &server;
            sink.read_exact(&mut header).expect("request header");
            let mut request = vec![0u8; u32::from_be_bytes(header) as usize];
            sink.read_exact(&mut request).expect("request body");
            let _ = sink.write_all(&((MAX_RESPONSE_BYTES + 1) as u32).to_be_bytes());
        });
        let mut connection = Connection::from_stream(client).expect("connection");
        let error = connection.info().expect_err("oversized reply");
        assert!(error.to_string().contains("reply length"), "{error}");
    }
}
