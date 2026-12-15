//! Wire client for the serve protocol: 4-byte big-endian length plus UTF-8
//! JSON. Every socket has bounded read and write timeouts.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::harness::assert_store_id;

pub const MAX_REQUEST_BYTES: u32 = 9 * 1024 * 1024;
pub const MAX_REPLY_BYTES: u32 = 40 * 1024 * 1024;
pub const READ_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reply {
    Result(Value),
    Error { code: String, message: String },
}

impl Reply {
    pub fn into_result(self) -> Value {
        match self {
            Reply::Result(value) => value,
            Reply::Error { code, message } => {
                panic!("expected a result, got error {code}: {message}")
            }
        }
    }

    pub fn into_error(self) -> (String, String) {
        match self {
            Reply::Error { code, message } => (code, message),
            Reply::Result(value) => panic!("expected an error, got result {value}"),
        }
    }
}

pub struct Client {
    stream: UnixStream,
}

impl Client {
    pub fn connect(path: &Path) -> io::Result<Self> {
        Self::connect_with(path, READ_TIMEOUT, READ_TIMEOUT)
    }

    pub fn connect_with(
        path: &Path,
        read_timeout: Duration,
        write_timeout: Duration,
    ) -> io::Result<Self> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(read_timeout))?;
        stream.set_write_timeout(Some(write_timeout))?;
        Ok(Self { stream })
    }

    pub fn set_read_timeout(&self, timeout: Duration) -> io::Result<()> {
        self.stream.set_read_timeout(Some(timeout))
    }

    pub fn write_declared_len(&mut self, length: u32) -> io::Result<()> {
        self.stream.write_all(&length.to_be_bytes())?;
        self.stream.flush()
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.stream.write_all(bytes)?;
        self.stream.flush()
    }

    pub fn write_frame(&mut self, body: &[u8]) -> io::Result<()> {
        let length =
            u32::try_from(body.len()).map_err(|_| invalid("frame exceeds u32".to_string()))?;
        self.write_declared_len(length)?;
        self.write_bytes(body)
    }

    pub fn send_request(&mut self, request: &Value) -> io::Result<()> {
        if !request.is_object() {
            return Err(invalid(format!("request must be an object: {request}")));
        }
        let body = serde_json::to_vec(&json!({"v": 1, "request": request}))
            .map_err(|error| invalid(error.to_string()))?;
        self.write_frame(&body)
    }

    pub fn send_raw(&mut self, envelope: &Value) -> io::Result<()> {
        let body = serde_json::to_vec(envelope).map_err(|error| invalid(error.to_string()))?;
        self.write_frame(&body)
    }

    pub fn read_reply(&mut self) -> io::Result<Reply> {
        let body = self.read_frame()?;
        parse_reply(&body)
    }

    pub fn read_prefix(&mut self) -> io::Result<u32> {
        let mut header = [0u8; 4];
        self.stream.read_exact(&mut header)?;
        Ok(u32::from_be_bytes(header))
    }

    fn read_frame(&mut self) -> io::Result<Vec<u8>> {
        let length = self.read_prefix()?;
        if length > MAX_REPLY_BYTES {
            return Err(invalid(format!(
                "declared reply of {length} bytes exceeds 40 MiB"
            )));
        }
        let mut body = vec![0u8; usize::try_from(length).expect("u32 fits usize")];
        self.stream.read_exact(&mut body)?;
        Ok(body)
    }

    pub fn try_call(&mut self, request: Value) -> io::Result<Reply> {
        self.send_request(&request)?;
        self.read_reply()
    }

    pub fn call(&mut self, request: Value) -> Reply {
        self.send_request(&request)
            .unwrap_or_else(|error| panic!("send request {request}: {error}"));
        self.read_reply()
            .unwrap_or_else(|error| panic!("read reply for {request}: {error}"))
    }

    pub fn ok(&mut self, request: Value) -> Value {
        self.call(request).into_result()
    }

    pub fn error(&mut self, request: Value) -> (String, String) {
        self.call(request).into_error()
    }
}

fn parse_reply(body: &[u8]) -> io::Result<Reply> {
    let value: Value = serde_json::from_slice(body)
        .map_err(|error| invalid(format!("reply is not JSON ({error}): {}", preview(body))))?;
    let object = value
        .as_object()
        .ok_or_else(|| invalid(format!("reply is not an object: {value}")))?;
    if object.get("v").and_then(Value::as_u64) != Some(1) {
        return Err(invalid(format!("reply version is not 1: {value}")));
    }
    match (object.get("result"), object.get("error")) {
        (Some(result), None) => Ok(Reply::Result(result.clone())),
        (None, Some(error)) => {
            let code = error
                .get("code")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid(format!("error reply has no string code: {value}")))?;
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .ok_or_else(|| invalid(format!("error reply has no string message: {value}")))?;
            if code.is_empty() || message.is_empty() {
                return Err(invalid(format!(
                    "error reply has an empty code or message: {value}"
                )));
            }
            Ok(Reply::Error {
                code: code.to_string(),
                message: message.to_string(),
            })
        }
        _ => Err(invalid(format!(
            "reply must carry exactly one of result or error: {value}"
        ))),
    }
}

pub fn preview(body: &[u8]) -> String {
    String::from_utf8_lossy(&body[..body.len().min(200)]).into_owned()
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub fn is_closed(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::UnexpectedEof
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::NotConnected
    )
}

pub fn info_request() -> Value {
    json!({"op": "info"})
}

pub fn shutdown_request() -> Value {
    json!({"op": "shutdown"})
}

pub fn put(entity: &str, payload: &str) -> Value {
    json!({"entity": entity, "operation": {"kind": "put", "payload": payload}})
}

pub fn put_at(entity: &str, event_time: i64, payload: &str) -> Value {
    json!({
        "entity": entity,
        "event_time": event_time,
        "operation": {"kind": "put", "payload": payload},
    })
}

pub fn commit_request(request_id: &str, mutations: Vec<Value>) -> Value {
    json!({"request_id": request_id, "mutations": mutations})
}

pub fn commit(request_id: &str, mutations: Vec<Value>) -> Value {
    json!({"op": "commit", "request": commit_request(request_id, mutations)})
}

pub fn subscribe_ok(client: &mut Client, name: &str, after: u64) -> Value {
    client.ok(json!({"op": "subscribe", "name": name, "after": after}))
}

pub fn poll_request(name: &str, wait_ms: u64) -> Value {
    json!({"op": "poll", "name": name, "wait_ms": wait_ms})
}

pub fn poll_ok(client: &mut Client, name: &str) -> Value {
    client.ok(poll_request(name, 0))
}

pub fn assert_refused_or_closed(client: &mut Client, context: &str) -> Option<(String, String)> {
    match client.read_reply() {
        Ok(Reply::Error { code, message }) => {
            assert!(!code.is_empty(), "{context}: empty error code");
            assert!(!message.is_empty(), "{context}: empty error message");
            Some((code, message))
        }
        Ok(Reply::Result(value)) => {
            panic!("{context}: invalid frame was accepted with result {value}")
        }
        Err(error) if is_closed(&error) => None,
        Err(error) => panic!("{context}: expected a refusal or close, got {error}"),
    }
}

pub fn wait_for_head(client: &mut Client, head: u64) -> Value {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let info = client.ok(info_request());
        if info["head"].as_u64() == Some(head) {
            return info;
        }
        if Instant::now() >= deadline {
            panic!("timed out waiting for head {head}; current info: {info}");
        }
        thread::sleep(Duration::from_millis(5));
    }
}

pub fn connect_ready(path: &Path, timeout: Duration) -> Client {
    let deadline = Instant::now() + timeout;
    loop {
        match try_connect_ready(path) {
            Ok(client) => return client,
            Err(last) => {
                if Instant::now() >= deadline {
                    panic!(
                        "no usable connection to {} within {timeout:?}: {last}",
                        path.display()
                    );
                }
            }
        }
        thread::sleep(Duration::from_millis(5));
    }
}

fn try_connect_ready(path: &Path) -> Result<Client, String> {
    let mut client = Client::connect(path).map_err(|error| error.to_string())?;
    match client.try_call(info_request()) {
        Ok(Reply::Result(_)) => Ok(client),
        Ok(Reply::Error { code, message }) => Err(format!("{code}: {message}")),
        Err(error) => Err(error.to_string()),
    }
}

pub fn assert_alive(path: &Path) {
    let mut client = connect_ready(path, Duration::from_secs(10));
    assert_store_id(&client.ok(info_request())["store_id"]);
}

pub fn assert_overload_refused(path: &Path) {
    let mut client = match Client::connect_with(
        path,
        Duration::from_millis(1500),
        Duration::from_millis(1500),
    ) {
        Ok(client) => client,
        Err(_) => return,
    };
    match client.read_reply() {
        Ok(reply) => assert_busy(reply),
        Err(error) if is_closed(&error) => {}
        Err(_) => match client.try_call(info_request()) {
            Ok(reply) => assert_busy(reply),
            Err(error) if is_closed(&error) => {}
            Err(error) => {
                panic!("overloaded server neither refused the client nor answered: {error}")
            }
        },
    }
}

fn assert_busy(reply: Reply) {
    match reply {
        Reply::Error { code, message } => {
            let lower = code.to_lowercase();
            assert!(
                lower.contains("busy")
                    || lower.contains("overload")
                    || lower.contains("limit")
                    || lower.contains("capacity")
                    || lower.contains("client"),
                "overload must report a busy code, got {code}: {message}"
            );
            assert!(!message.is_empty(), "overload error message is empty");
        }
        Reply::Result(value) => {
            panic!("overloaded server admitted a client or command with result {value}")
        }
    }
}

pub fn graceful_shutdown(client: &mut Client) -> bool {
    let value = client.ok(shutdown_request());
    value.as_bool().expect("shutdown returns a boolean")
}
