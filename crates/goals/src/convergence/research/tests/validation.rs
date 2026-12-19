use super::*;
use crate::convergence::research::validate::{MAX_RAW_BYTES, MAX_SOURCES};

fn is_err(raw: &[u8]) -> bool {
    index(raw, &[]).is_err()
}

#[test]
fn rejects_unknown_fields_schema_task_and_malformed_input() {
    let base = serde_json::json!({
        "schema": INTAKE_SCHEMA,
        "task": TASK,
        "sources": [source("one")],
    });
    let mut extra_top = base.clone();
    extra_top["unexpected"] = serde_json::json!(true);
    assert!(is_err(&serde_json::to_vec(&extra_top).unwrap()));

    let mut extra_source = base.clone();
    extra_source["sources"][0]["flags"] = serde_json::json!("unknown");
    assert!(is_err(&serde_json::to_vec(&extra_source).unwrap()));

    let mut wrong_schema = base.clone();
    wrong_schema["schema"] = serde_json::json!("qoredb-goals/research-intake/v2");
    assert!(is_err(&serde_json::to_vec(&wrong_schema).unwrap()));

    let mut wrong_task = base.clone();
    wrong_task["task"] = serde_json::json!("qoredb.other");
    assert!(is_err(&serde_json::to_vec(&wrong_task).unwrap()));

    assert!(is_err(b""));
    assert!(is_err(b"{"));
    assert!(is_err(b"null"));
    assert!(is_err(b"[]"));
}

#[test]
fn rejects_blank_control_long_fields_and_bad_slugs() {
    for field in ["title", "section", "finding", "limit", "test"] {
        let mut item = source("one");
        let value = match field {
            "title" => &mut item.title,
            "section" => &mut item.section,
            "finding" => &mut item.finding,
            "limit" => &mut item.limit,
            _ => &mut item.test,
        };
        *value = "  \t ".to_string();
        assert!(is_err(&intake(vec![item])), "blank {field}");
    }
    let mut newline = source("one");
    newline.finding = "line\nbreak".to_string();
    assert!(is_err(&intake(vec![newline])));

    let mut long_title = source("one");
    long_title.title = "a".repeat(161);
    assert!(is_err(&intake(vec![long_title])));
    let mut long_finding = source("one");
    long_finding.finding = "a".repeat(385);
    assert!(is_err(&intake(vec![long_finding])));
    let mut long_limit = source("one");
    long_limit.limit = "a".repeat(257);
    assert!(is_err(&intake(vec![long_limit])));
    let mut long_test = source("one");
    long_test.test = "a".repeat(257);
    assert!(is_err(&intake(vec![long_test])));

    let long_slug = "a".repeat(65);
    for slug in [
        "One",
        "two words",
        "a/b",
        "../one",
        ".",
        "..",
        "",
        long_slug.as_str(),
    ] {
        let mut item = source("one");
        item.id = slug.to_string();
        assert!(is_err(&intake(vec![item])), "slug {slug}");
    }
    let mut blank_url = source("one");
    blank_url.url = " ".to_string();
    assert!(is_err(&intake(vec![blank_url])));
}

#[test]
fn rejects_invalid_dates_and_accepts_leap_day() {
    for date in [
        "2026-13-01",
        "2026-00-10",
        "2026-02-30",
        "2025-02-29",
        "2026-04-31",
        "2026-1-01",
        "2026-01-1",
        "20260101",
        "0000-01-01",
        "2026-01-01x",
    ] {
        let mut item = source("one");
        item.reviewed = date.to_string();
        assert!(is_err(&intake(vec![item])), "date {date}");
    }
    let mut leap = source("one");
    leap.reviewed = "2024-02-29".to_string();
    assert!(index(&intake(vec![leap]), &[]).is_ok());
}

#[test]
fn rejects_paths_and_untrusted_urls_but_accepts_https_domains() {
    for url in [
        "/etc/passwd",
        "../secret",
        "file:///tmp/source.pdf",
        "http://example.com/paper",
        "https:///etc/passwd",
        "https://../etc/passwd",
        "https://example.com/../secret",
        "https://localhost/paper",
        "https://user@example.com/paper",
        "https://example.com\\paper",
        "https://example.com/paper with space",
        "https://example",
        "https://example.1/paper",
        "https://[zz]/x",
    ] {
        let mut item = source("one");
        item.url = url.to_string();
        assert!(is_err(&intake(vec![item])), "url {url}");
    }
    let mut valid = source("one");
    valid.url = "https://doi.org/10.14778/example?x=1#section".to_string();
    assert!(index(&intake(vec![valid]), &[]).is_ok());
}

#[test]
fn rejects_duplicate_ids_and_duplicate_url_section_pairs() {
    let first = source("one");
    let mut same_id = source("one");
    same_id.url = "https://example.com/other".to_string();
    assert!(is_err(&intake(vec![first.clone(), same_id])));

    let mut same_location = source("two");
    same_location.url = first.url.clone();
    same_location.section = first.section.clone();
    assert!(is_err(&intake(vec![first.clone(), same_location])));

    let mut other_section = source("three");
    other_section.url = first.url.clone();
    other_section.section = "later section".to_string();
    assert!(index(&intake(vec![first, other_section]), &[]).is_ok());
}

#[test]
fn caps_sources_and_raw_input_and_handles_large_garbage_without_panics() {
    let many: Vec<Source> = (0..=MAX_SOURCES)
        .map(|index| source(&format!("s{index}")))
        .collect();
    assert!(is_err(&intake(many)));

    let mut at_cap: Vec<Source> = (0..MAX_SOURCES)
        .map(|index| source(&format!("s{index}")))
        .collect();
    at_cap[0].finding = "history".to_string();
    assert!(index(&intake(at_cap), &[]).is_ok());

    let mut oversized = vec![b' '; MAX_RAW_BYTES + 1];
    assert!(is_err(&oversized));
    oversized[0] = b'{';
    assert!(is_err(&oversized));
}
