//! Strict NDJSON request parsing into engine types. Decoding uses the engine's
//! typed schema so duplicate and unknown fields are errors, not silently
//! accepted. Errors never echo a field value, so a malformed record cannot leak
//! payload or request IDs through diagnostics.

use std::fmt;

use qoredb::{CommitRequest, Mutation};
use serde::Deserialize;
use serde::de::{self, Deserializer, Visitor};
use serde_json::error::Category;

/// One parsed line, or a structural reason the line is not a commit request.
#[derive(Debug)]
pub struct ParseError {
    pub class: &'static str,
    pub message: String,
}

impl ParseError {
    fn new(class: &'static str, message: impl Into<String>) -> Self {
        Self {
            class,
            message: message.into(),
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireRequest {
    #[serde(default, deserialize_with = "request_id")]
    request_id: Option<String>,
    mutations: Vec<Mutation>,
}

/// Distinguishes an absent `request_id` (default `None`, so the caller can
/// generate one from the physical line) from an explicit `null` or non-string,
/// which stay errors as before.
fn request_id<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    struct RequestId;

    impl<'de> Visitor<'de> for RequestId {
        type Value = Option<String>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a string request_id")
        }

        fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
            Err(E::custom("request_id must be a string"))
        }

        fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
            Err(E::custom("request_id must be a string"))
        }

        fn visit_some<D2: Deserializer<'de>>(
            self,
            deserializer: D2,
        ) -> Result<Self::Value, D2::Error> {
            String::deserialize(deserializer)
                .map(Some)
                .map_err(|_| de::Error::custom("request_id must be a string"))
        }
    }

    deserializer.deserialize_option(RequestId)
}

/// Parse one NDJSON line. `request_id` must be supplied by the caller or
/// deterministically derived from `prefix` and the physical line number, so a
/// retried replay reuses the same IDs.
pub fn parse_request(
    line: &[u8],
    line_number: u64,
    prefix: Option<&str>,
) -> Result<(CommitRequest, bool), ParseError> {
    let line = std::str::from_utf8(line)
        .map_err(|_| ParseError::new("invalid_utf8", "line is not valid UTF-8"))?;
    let line = line.trim();
    let wire: WireRequest = serde_json::from_str(line).map_err(json_error)?;
    let (request_id, generated) = match wire.request_id {
        Some(id) if !id.is_empty() => (id, false),
        Some(_) => {
            return Err(ParseError::new(
                "invalid_request_id",
                "request_id must not be empty",
            ));
        }
        None => {
            let prefix = prefix.ok_or_else(|| {
                ParseError::new(
                    "missing_request_id_prefix",
                    "line has no request_id; pass --request-id-prefix for stable generated IDs",
                )
            })?;
            (format!("{prefix}/{line_number}"), true)
        }
    };
    Ok((
        CommitRequest {
            request_id,
            mutations: wire.mutations,
        },
        generated,
    ))
}

/// A schema error may name a duplicate, unknown or missing field (a structural
/// key). Any other data error is reported without the offending value.
fn json_error(error: serde_json::Error) -> ParseError {
    if error.classify() == Category::Data {
        let text = error.to_string();
        let structural = text.starts_with("duplicate field")
            || text.starts_with("unknown field")
            || text.starts_with("missing field")
            || text.starts_with("request_id must be");
        if structural {
            let class = if text.starts_with("request_id must be") {
                "invalid_request_id"
            } else {
                "invalid_schema"
            };
            return ParseError::new(class, text);
        }
        return ParseError::new(
            "invalid_schema",
            format!(
                "record does not match the ingest schema at line {} column {}",
                error.line(),
                error.column()
            ),
        );
    }
    ParseError::new(
        "invalid_json",
        format!(
            "invalid JSON syntax at line {} column {}",
            error.line(),
            error.column()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb::Operation;

    #[test]
    fn parses_explicit_request_id_and_operations() {
        let line = br#"{"request_id":"tx-9","mutations":[{"entity":"a","event_time":7,"operation":{"kind":"put","payload":"hi"}},{"entity":"b","operation":{"kind":"delete","reason":"gone"}},{"entity":"c","operation":{"kind":"restore","payload":"back"}}]}"#;
        let (request, generated) = parse_request(line, 1, None).unwrap();
        assert!(!generated);
        assert_eq!(request.request_id, "tx-9");
        assert_eq!(request.mutations.len(), 3);
        assert_eq!(request.mutations[0].event_time, Some(7));
        assert!(matches!(
            request.mutations[1].operation,
            Operation::Delete { .. }
        ));
        assert!(matches!(
            request.mutations[2].operation,
            Operation::Restore { .. }
        ));
    }

    #[test]
    fn generated_request_id_is_deterministic_and_line_based() {
        let line = br#"{"mutations":[]}"#;
        let (first, generated) = parse_request(line, 42, Some("import")).unwrap();
        let (second, _) = parse_request(line, 42, Some("import")).unwrap();
        assert!(generated);
        assert_eq!(first.request_id, "import/42");
        assert_eq!(first.request_id, second.request_id);
    }

    #[test]
    fn rejects_missing_id_without_prefix_and_bad_operation() {
        assert!(
            parse_request(br#"{"mutations":[]}"#, 1, None)
                .unwrap_err()
                .to_string()
                .contains("request-id-prefix")
        );
        assert!(parse_request(
            br#"{"request_id":"x","mutations":[{"entity":"a","operation":{"kind":"explode"}}]}"#,
            1,
            None
        )
        .is_err());
    }

    #[test]
    fn rejects_duplicate_unknown_and_null_fields() {
        for line in [
            br#"{"request_id":"a","request_id":"b","mutations":[]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[],"mutations":[]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[],"extra":1}"#.as_slice(),
            br#"{"request_id":null,"mutations":[]}"#.as_slice(),
            br#"{"request_id":7,"mutations":[]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[{"entity":"x","mystery":1,"operation":{"kind":"delete","reason":"r"}}]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[{"entity":"x","event_time":1.5,"operation":{"kind":"put","payload":"p"}}]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[{"entity":"x","operation":{"kind":"put"}}]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[{"entity":"x","operation":{"kind":"put","payload":"p","reason":"r"}}]}"#.as_slice(),
            br#"{"request_id":"a","mutations":[{"entity":"x","operation":{"kind":"put","kind":"delete","payload":"p"}}]}"#.as_slice(),
        ] {
            assert!(
                parse_request(line, 1, Some("p")).is_err(),
                "line should be rejected: {}",
                String::from_utf8_lossy(line)
            );
        }
    }

    #[test]
    fn accepts_absent_and_null_event_time_but_rejects_non_integer() {
        let (request, _) = parse_request(
            br#"{"request_id":"a","mutations":[{"entity":"x","event_time":null,"operation":{"kind":"put","payload":"p"}}]}"#,
            1,
            None,
        )
        .unwrap();
        assert_eq!(request.mutations[0].event_time, None);
        assert!(
            parse_request(
                br#"{"request_id":"a","mutations":[{"entity":"x","event_time":"now","operation":{"kind":"put","payload":"p"}}]}"#,
                1,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn errors_do_not_echo_values_or_request_ids() {
        let secret = br#"{"request_id":"PRIVATE-ID","mutations":"SECRET-PAYLOAD"}"#;
        let error = parse_request(secret, 3, None).unwrap_err().to_string();
        assert!(!error.contains("SECRET-PAYLOAD"), "leaked payload: {error}");
        assert!(!error.contains("PRIVATE-ID"), "leaked ID: {error}");
    }
}
