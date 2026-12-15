//! Eligibility gates for dictionary records.
//!
//! A dictionary record is only a version reference: it may reuse one previous
//! independent Put of the same key inside the same sealed range, never another
//! key, never a skip over the immediate predecessor, never a multi-event
//! transaction and never a chain. Its base must stay within twice its own
//! canonical length, both must fit 32 KiB, and it must save at least
//! max(64, ceil(independent frame length / 8)) over the independent winner.
use super::*;
use qoredb::service::FramePacking;

fn rejected(
    writes: &[(String, String)],
    rows: usize,
    why: &str,
) -> (tempfile::TempDir, Running, Client) {
    let (dir, server, mut c) = packed(writes, rows, FramePacking::Temporal);
    let status = c.packing().unwrap();
    assert_eq!(status.temporal, 0, "{why}");
    assert_eq!(status.independent + status.unchanged, status.transactions);
    assert_eq!(status.anchor_bytes, 0);
    (dir, server, c)
}

#[test]
fn dictionary_records_need_the_same_key_and_its_immediate_predecessor() {
    let base = format!("packtoken {}", noise(41, 5120));

    // B has no earlier version, so A's frame cannot be borrowed for B.
    let writes = vec![
        ("pack/a".to_string(), base.clone()),
        ("pack/b".to_string(), near_copy(&base, 1, 20)),
        ("pack/b".to_string(), near_copy(&base, 2, 20)),
        ("pack/a".to_string(), near_copy(&base, 3, 20)),
    ];
    let packed = packed(&writes, ROWS, FramePacking::Temporal);
    let (_dir, _server, mut c) = packed;
    let status = c.packing().unwrap();
    assert_eq!(
        status.temporal, 2,
        "only the two same-key successors may reference their own predecessor"
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/a", &key_payloads(&writes, "pack/a"));
    assert_history(&mut c, &cut, "pack/b", &key_payloads(&writes, "pack/b"));
    drop(c);

    // The base must be the immediate predecessor, not an earlier version.
    let unrelated = format!("packtoken {}", noise(42, 4096));
    let writes = vec![
        ("pack/a".to_string(), base.clone()),
        ("pack/a".to_string(), unrelated.clone()),
        ("pack/a".to_string(), near_copy(&base, 4, 20)),
        ("pack/a".to_string(), near_copy(&unrelated, 5, 20)),
    ];
    let (dir, server, mut c) = rejected(
        &writes,
        ROWS,
        "a skipped-over base is not the immediate predecessor",
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/a", &key_payloads(&writes, "pack/a"));
    drop(c);
    drop(server);
    drop(dir);
}

#[test]
fn dictionary_records_require_the_baseline_to_share_the_sealed_range() {
    let base = format!("packtoken {}", noise(51, 5120));
    let writes: Vec<(String, String)> = (0..4)
        .map(|i| {
            let payload = if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 60 + i as u64, 16)
            };
            ("pack/doc".to_string(), payload)
        })
        .collect();
    // One frame per range: every predecessor lives in an earlier range.
    let (dir, server, mut c) = rejected(
        &writes,
        1,
        "a dictionary cannot cross a sealed range boundary",
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &key_payloads(&writes, "pack/doc"));
    drop(c);
    drop(server);
    drop(dir);
}

#[test]
fn dictionary_records_require_a_single_put() {
    let base = format!("packtoken {}", noise(61, 5120));
    let next = near_copy(&base, 62, 16);
    let co = format!("packtoken {}", noise(63, 2048));
    let (dir, server, mut c) = packed_with(
        2,
        FramePacking::Temporal,
        |store| {
            write_store(store, "pack/doc", &base, 1);
            store
                .commit(&CommitRequest {
                    request_id: "co".into(),
                    mutations: vec![put("pack/doc", &next, 2), put("pack/other", &co, 3)],
                })
                .unwrap();
        },
        2,
    );
    let status = c.packing().unwrap();
    assert_eq!(
        status.temporal, 0,
        "a co-written transaction is not a single Put predecessor"
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &[base, next]);
    drop(c);
    drop(server);
    drop(dir);
}

#[test]
fn dictionary_records_enforce_anchor_ratio_and_canonical_length_bounds() {
    let big = format!("packtoken {}", noise(71, 20 * 1024));
    let small = prefix_copy(&big, 9 * 1024);
    let writes = vec![
        ("pack/doc".to_string(), big.clone()),
        ("pack/doc".to_string(), small.clone()),
    ];
    let (dir, server, mut c) = rejected(
        &writes,
        2,
        "a base longer than twice its dependent cannot be an anchor",
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &[big, small]);
    drop(c);
    drop(server);
    drop(dir);

    // Equal-length near copies are admitted.
    let base = format!("packtoken {}", noise(72, 9 * 1024));
    let writes = vec![
        ("pack/doc".to_string(), base.clone()),
        ("pack/doc".to_string(), near_copy(&base, 73, 16)),
    ];
    let (_dir, _server, mut c) = packed(&writes, 2, FramePacking::Temporal);
    let status = c.packing().unwrap();
    assert_eq!(
        status.temporal, 1,
        "an equal-length same-key near copy is the intended dictionary case"
    );
    assert!(status.anchor_bytes > 0);
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &key_payloads(&writes, "pack/doc"));
    drop(c);

    // The dependent must fit 32 KiB of canonical bytes even though the base
    // would pass both the ratio and the saving threshold.
    let base = format!("packtoken {}", noise(74, 15 * 1024));
    let dependent = format!("{}{}", base, noise(75, 19 * 1024));
    let (dir, server, mut c) = rejected(
        &[
            ("pack/doc".to_string(), base.clone()),
            ("pack/doc".to_string(), dependent.clone()),
        ],
        2,
        "a dependent over 32 KiB canonical bytes cannot be dictionary coded",
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &[base, dependent]);
    drop(c);
    drop(server);
    drop(dir);
}

#[test]
fn dictionary_records_must_beat_the_independent_winner_by_the_required_margin() {
    // Both frames already compress to a few dozen bytes, so no dictionary
    // record can save max(64, ceil(independent length / 8)) more.
    let base = "a".repeat(8 * 1024);
    let writes: Vec<(String, String)> = (0..4)
        .map(|i| {
            let payload = if i == 0 {
                base.clone()
            } else {
                near_copy(&base, 90 + i as u64, 8)
            };
            ("pack/doc".to_string(), payload)
        })
        .collect();
    let (dir, server, mut c) = rejected(
        &writes,
        ROWS,
        "a dictionary that cannot beat the independent winner must be refused",
    );
    let cut = c.pin("main", None).unwrap();
    assert_history(&mut c, &cut, "pack/doc", &key_payloads(&writes, "pack/doc"));
    drop(c);
    drop(server);
    drop(dir);
}
