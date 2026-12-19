use super::*;
use qoredb_goals::order::file::{Round, Stamp};

fn round(start: u64, first: u64, second: u64) -> Round {
    Round {
        begin_ns: start,
        body: None,
        cut: [
            Stamp {
                member: 0,
                start_ns: start,
                returned_ns: start + first,
                finish_ns: start + first,
            },
            Stamp {
                member: 1,
                start_ns: start + 1,
                returned_ns: start + 1 + second,
                finish_ns: start + 1 + second,
            },
        ],
        done_ns: start + second + 2,
    }
}

fn valid_inputs(domain: [u8; 16]) -> Inputs {
    let cfg = expect::config(domain);
    let mut windows = Vec::new();
    for shape in order::wave::SHAPES {
        let expected = history::waves::expected(domain, shape).unwrap();
        let image = file::oracle::image(domain, shape).unwrap();
        for ordinal in 0..expect::window_count(shape) {
            let run = &expected.runs[ordinal];
            let record = &image.records[ordinal];
            let bounds = bounds::window_bounds(shape, &expected, &cfg, ordinal).unwrap();
            let steps = bounds
                .iter()
                .map(|bound| Hop {
                    kind: bound.kind.to_owned(),
                    request: bound.request.min,
                    response: bound.response.min,
                    withheld: bound.withheld.min,
                    local: bound.local.min,
                })
                .collect();
            windows.push(Window {
                shape: expect::shape_name(shape).to_owned(),
                ordinal,
                record_sha256: sha256_hex(record),
                record_bytes: record.len() as u64,
                useful_bytes: run.useful,
                committed: expect::committed_count(run).unwrap(),
                probes: number(&run.plan["work"], "probes").unwrap(),
                steps,
            });
        }
    }
    let (restored, refused) = expect::gap_counts();
    Inputs {
        schema: SCHEMA.to_owned(),
        qualification_evidence: false,
        file_sha256: "a".repeat(64),
        wave_sha256: "b".repeat(64),
        file_binary_sha256: "c".repeat(64),
        wave_binary_sha256: "d".repeat(64),
        domain,
        physical_files: expect::expected_physical_files().unwrap(),
        gap_restored: restored,
        gap_refused: refused,
        local_best_ns: 646_641,
        windows,
    }
}

#[test]
fn recovery_counts_and_physical_files_match_the_checked_archive() {
    assert_eq!(expect::gap_counts(), (54, 144));
    assert_eq!(expect::expected_physical_files().unwrap(), 912);
    assert_eq!(expect::total_windows(), 10);
}

#[test]
fn local_best_is_the_minimum_widest_member_cut_interval() {
    let rounds = [round(10, 30, 20), round(100, 5, 8)];
    assert_eq!(expect::best_cut(&rounds).unwrap(), 8);
    let empty: [Round; 0] = [];
    assert!(expect::best_cut(&empty).is_err());
    let mut bad = [round(10, 30, 20)];
    bad[0].cut[0].returned_ns = 10;
    bad[0].cut[0].finish_ns = 10;
    assert!(expect::best_cut(&bad).is_err());
}

#[test]
fn only_reply_after_the_first_has_named_pre_reads() {
    let domain = [7u8; 16];
    let cfg = expect::config(domain);
    for shape in order::wave::SHAPES {
        let expected = history::waves::expected(domain, shape).unwrap();
        for ordinal in 0..expect::window_count(shape) {
            let bounds = bounds::window_bounds(shape, &expected, &cfg, ordinal).unwrap();
            let kinds: Vec<_> = bounds.iter().map(|bound| bound.kind).collect();
            let mut wanted = Vec::new();
            if shape == order::wave::Shape::Reply && ordinal > 0 {
                wanted.push("View");
                wanted.push("Observe");
                wanted.extend(["View"; 7]);
            }
            wanted.extend(["Offer", "Publish", "LearnRun", "View", "Follow"]);
            assert_eq!(kinds, wanted);
            for bound in &bounds {
                if matches!(bound.kind, "Publish" | "LearnRun") {
                    assert_eq!(bound.withheld.min, 0);
                } else {
                    assert!(bound.withheld.min > 0);
                }
                assert!(bound.request.min > 0 && bound.response.min > 0);
                assert!(bound.local.min > 0 && bound.local.max >= bound.local.min);
            }
        }
    }
}

#[test]
fn reconstruct_extracts_scalar_documents_with_absolute_shape_positions() {
    let inputs = valid_inputs([5u8; 16]);
    let documents = reconstruct(&inputs).unwrap();
    assert_eq!(documents.len(), 10);
    assert_eq!(
        documents.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![32, 32, 32, 32, 20, 20, 32, 32, 32, 32]
    );
    let first = &documents[0][0];
    assert_eq!((first.key, first.position, first.ordinal), (0, 1, 0));
    assert_eq!(
        documents[0].iter().map(|doc| doc.text.len()).sum::<usize>() as u64,
        inputs.windows[0].useful_bytes
    );
    let last = documents[9].last().unwrap();
    assert_eq!((last.position, last.ordinal), (8, 3));
}

#[test]
fn reconstruct_rejects_changed_metadata() {
    let valid = valid_inputs([6u8; 16]);
    let mut bad = valid.clone();
    bad.schema = "other".into();
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.qualification_evidence = true;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.physical_files += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.gap_restored += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.local_best_ns = 0;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].record_sha256 = "0".repeat(64);
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].record_bytes += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].useful_bytes += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].committed += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].probes += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows.swap(0, 1);
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].ordinal = 1;
    assert!(reconstruct(&bad).is_err());
}

#[test]
fn reconstruct_rejects_changed_hops_and_charges() {
    let valid = valid_inputs([8u8; 16]);
    let mut bad = valid.clone();
    bad.windows[0].steps[0].kind = "View".into();
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].steps[0].request += 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].steps[0].response += 10_000;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].steps[0].local += 10_000;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    let publish = bad.windows[0]
        .steps
        .iter()
        .position(|hop| hop.kind == "Publish")
        .unwrap();
    bad.windows[0].steps[publish].withheld = 1;
    assert!(reconstruct(&bad).is_err());
    let mut bad = valid.clone();
    bad.windows[0].steps.pop();
    assert!(reconstruct(&bad).is_err());
}
