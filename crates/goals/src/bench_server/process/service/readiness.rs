//! Bounded readiness output and the failure description for one child.
use super::DRAIN_LIMIT;
use qoredb_goals::GoalError;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::Child;
use std::sync::mpsc::{self, Receiver};

fn snippet(text: &str) -> String {
    text.trim().chars().take(2000).collect()
}

pub(super) fn describe_failure(
    binary: &Path,
    log: &Path,
    cause: String,
    child: &mut Child,
) -> GoalError {
    let tail = File::open(log)
        .ok()
        .and_then(|file| {
            let mut text = String::new();
            file.take(DRAIN_LIMIT as u64)
                .read_to_string(&mut text)
                .ok()
                .map(|_| text)
        })
        .map(|text| snippet(&text))
        .unwrap_or_default();
    let status = child
        .try_wait()
        .ok()
        .flatten()
        .map(|status| format!("{:?}", status.code()))
        .unwrap_or_else(|| "running".into());
    GoalError::Invalid(format!(
        "{} serve did not become ready: {cause} (exit {status}); stderr: {tail}",
        binary.display()
    ))
}

pub(super) fn readiness_reader(
    stdout: impl Read + Send + 'static,
) -> Receiver<Result<String, GoalError>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stdout.take(DRAIN_LIMIT as u64 + 1));
        let mut line = String::new();
        let mut sent = false;
        let mut total = 0usize;
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(read) => {
                    total += read;
                    if total > DRAIN_LIMIT {
                        break;
                    }
                    if sent || line.trim().is_empty() {
                        continue;
                    }
                    if line.len() > DRAIN_LIMIT {
                        let _ =
                            tx.send(Err(GoalError::Invalid("readiness line is too long".into())));
                    } else {
                        let _ = tx.send(Ok(line.trim().to_string()));
                    }
                    sent = true;
                }
                Err(error) => {
                    let _ = tx.send(Err(GoalError::Io(error)));
                    break;
                }
            }
        }
        if !sent {
            let _ = tx.send(Err(GoalError::Invalid(
                "service closed stdout before readiness".into(),
            )));
        }
    });
    rx
}
