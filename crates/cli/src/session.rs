//! A line-oriented client, not another server protocol or authority.
use crate::{Failure, Result, args::Args, fail, output, service};
use qoredb::service::{Client, ClientError, MAX_REQUEST, Request, VERSION};
use serde_json::json;
use std::io::{self, BufRead, Read, Write};

pub(super) const HELP: &str = concat!(
    "usage: qoredb session [FILE|-] --socket PATH [--store-id 32_LOWERCASE_HEX_DIGITS]\n\n",
    "One operation per LF-terminated JSON line. Default stdin. Each reply is flushed immediately.\n",
    "Use the same process for begin, tx_point/tx_range/tx_search, tx_write and tx_commit.\n",
    "Use tx_prepare instead of tx_commit to obtain an exact retryable intent; it does not commit.\n",
    "Stops at the first error (1), bad input or unfinished transaction (2), or new conflict (3).\n",
    "No automatic retry. Earlier commits stand. See docs/session.md."
);

pub(super) fn run(args: &Args, out: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["socket", "store-id"])?;
    args.reject_extra_positionals(1)?;
    let path = service::path(args)?;
    let expected = args.value("store-id");
    if expected.is_some_and(|s| {
        s.len() != 32
            || !s
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    }) {
        return Err(Failure::usage(
            "--store-id requires 32 lowercase hex digits",
        ));
    }
    let mut client = Client::connect(path).map_err(fail)?;
    if expected.is_some_and(|s| s != client.store_id().to_string()) {
        return Err(Failure::new("socket serves a different store"));
    }
    match args.optional_arg(0) {
        None | Some("-") => exchange(&mut client, io::stdin().lock(), out),
        Some(path) => exchange(
            &mut client,
            io::BufReader::new(std::fs::File::open(path).map_err(fail)?),
            out,
        ),
    }
}

fn decode(line: &[u8]) -> Result<Request> {
    if line.last() != Some(&b'\n') {
        return Err(Failure::usage(if line.len() > MAX_REQUEST {
            "session request exceeds 9 MiB"
        } else {
            "unterminated session request; require LF"
        }));
    }
    let request: Request = serde_json::from_slice(line)
        .map_err(|e| Failure::usage(format!("invalid session request at column {}", e.column())))?;
    if matches!(
        request,
        Request::Shutdown {} | Request::CodeScrubReturn { .. }
    ) {
        return Err(Failure::usage("operator action not allowed in session"));
    }
    Ok(request)
}

fn error(out: &mut dyn Write, code: &str, failure: Failure) -> Result<()> {
    output::emit(
        out,
        &json!({"v":VERSION,"error":{"code":code,"message":failure.message}}),
    )?;
    Err(failure)
}

fn exchange(client: &mut Client, mut input: impl BufRead, out: &mut dyn Write) -> Result<()> {
    let mut active = false;
    let mut line = Vec::new();
    loop {
        line.clear();
        // Never buffer a whole stream. Never interpret a truncated final commit.
        let n = input
            .by_ref()
            .take(MAX_REQUEST as u64 + 1)
            .read_until(b'\n', &mut line)
            .map_err(fail)?;
        if n == 0 {
            return if active {
                Err(Failure::usage("unfinished transaction discarded at EOF"))
            } else {
                Ok(())
            };
        }
        let request = match decode(&line) {
            Ok(request) => request,
            Err(e) => return error(out, "input", e),
        };
        let submitting = matches!(
            request,
            Request::BranchTransact { .. } | Request::Transact { .. } | Request::TxCommit {}
        );
        match request {
            Request::Begin { .. } => active = true,
            Request::TxAbort {} | Request::TxCommit {} | Request::TxPrepare {} => active = false,
            _ => {}
        }
        let result = match client.request(request) {
            Ok(result) => result,
            Err(ClientError::Remote(fault)) => {
                return error(out, &fault.code, Failure::new(fault.message));
            }
            Err(ClientError::Invalid(reason)) => {
                return error(out, "input", Failure::usage(reason));
            }
            Err(e @ ClientError::LostReply(_)) => return error(out, "lost_reply", fail(e)),
            Err(e @ ClientError::Connect(_)) => return error(out, "connection", fail(e)),
        };
        // Both main and branch submissions return a top-level decision.
        // Looking up an old conflict is a successful read.
        let conflict = if submitting {
            match result["status"].as_str() {
                Some("committed" | "read_only") => false,
                Some("conflict") => true,
                _ => {
                    return error(
                        out,
                        "lost_reply",
                        Failure::new(
                            "invalid decision reply; check the original request ID before retrying",
                        ),
                    );
                }
            }
        } else {
            false
        };
        let mut reply = json!({"v":VERSION});
        reply["result"] = result;
        output::emit(out, &reply).map_err(|e| {
            Failure::new(format!(
                "cannot deliver session reply; check submitted request IDs before retrying: {e}"
            ))
        })?;
        if conflict {
            return Err(Failure {
                message: "transaction conflicted".into(),
                code: 3,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_complete_single_requests_are_allowed() {
        for line in [
            "{\"op\":\"tx_commit\"}",
            "{\"op\":\"info\"} {\"op\":\"tx_commit\"}\n",
            "{\"op\":\"shutdown\"}\n",
            "{\"op\":\"code_scrub_return\",\"group\":0}\n",
            "{\"op\":\"tx_commit\",\"other\":\"private\"}\n",
            "\n",
        ] {
            let error = decode(line.as_bytes()).unwrap_err();
            assert_eq!(error.code, 2);
            assert!(!error.message.contains("private"));
        }
        assert!(matches!(
            decode(b"{\"op\":\"tx_commit\"}\r\n"),
            Ok(Request::TxCommit {})
        ));
    }
}
