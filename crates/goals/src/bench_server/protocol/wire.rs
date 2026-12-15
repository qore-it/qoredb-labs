use super::{GoalError, MAX_REQUEST_BYTES, MAX_RESPONSE_BYTES, OP_TIMEOUT, VERSION};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub(super) fn decode_reply(value: Value) -> Result<Value, GoalError> {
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

pub struct Connection {
    stream: UnixStream,
    deadline: Instant,
}

fn remaining(end: Instant) -> Result<Duration, GoalError> {
    end.checked_duration_since(Instant::now())
        .filter(|t| !t.is_zero())
        .ok_or_else(|| GoalError::Invalid("service operation deadline exceeded".into()))
}

impl Connection {
    pub fn connect(path: &Path, deadline: Instant) -> Result<Self, GoalError> {
        let path = path.to_owned();
        let (send, recv) = mpsc::sync_channel(1);
        std::thread::Builder::new().spawn(move || {
            let _ = send.send(UnixStream::connect(path));
        })?;
        let stream = recv
            .recv_timeout(remaining(deadline)?.min(OP_TIMEOUT))
            .map_err(|_| GoalError::Invalid("service connection timeout".into()))??;
        Ok(Self { stream, deadline })
    }

    #[cfg(test)]
    pub(super) fn from_stream(stream: UnixStream) -> Result<Self, GoalError> {
        stream.set_read_timeout(Some(OP_TIMEOUT))?;
        Ok(Self {
            stream,
            deadline: Instant::now() + OP_TIMEOUT,
        })
    }

    pub fn call(&mut self, request: Value) -> Result<Value, GoalError> {
        let end = self.deadline.min(Instant::now() + OP_TIMEOUT);
        let bytes = serde_json::to_vec(&json!({"v":VERSION,"request":request}))?;
        if bytes.len() > MAX_REQUEST_BYTES {
            return Err(GoalError::Invalid("request exceeds wire limit".into()));
        }
        let word = (bytes.len() as u32).to_be_bytes();
        for mut part in [word.as_slice(), bytes.as_slice()] {
            while !part.is_empty() {
                self.stream.set_write_timeout(Some(remaining(end)?))?;
                let n = self.stream.write(part)?;
                if n == 0 {
                    return Err(GoalError::Invalid(
                        "service connection closed on write".into(),
                    ));
                }
                part = &part[n..];
            }
        }
        let mut header = [0; 4];
        self.read(&mut header, end)?;
        let size = u32::from_be_bytes(header) as usize;
        if !(1..=MAX_RESPONSE_BYTES).contains(&size) {
            return Err(GoalError::Invalid(format!(
                "reply length {size} is invalid"
            )));
        }
        let mut bytes = vec![0; size];
        self.read(&mut bytes, end)?;
        decode_reply(serde_json::from_slice(&bytes)?)
    }

    fn read(&mut self, mut buf: &mut [u8], end: Instant) -> Result<(), GoalError> {
        while !buf.is_empty() {
            self.stream.set_read_timeout(Some(remaining(end)?))?;
            let n = self.stream.read(buf)?;
            if n == 0 {
                return Err(GoalError::Invalid("service closed during response".into()));
            }
            buf = &mut buf[n..];
        }
        Ok(())
    }
}
