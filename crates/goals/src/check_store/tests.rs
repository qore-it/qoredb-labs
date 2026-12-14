use qoredb_goals::GoalError;

use super::compare::{self, Item, SearchAnswer};
use super::model::{self, Answer, Selection};
use super::plan::{self, Op, Phase, Plan, SelectorKind};
use super::process;
use super::report::{Artifact, Session};

const STORE: [u8; 16] = [3u8; 16];

fn expectation<'a>(selector: &'a str, path: Option<&'a str>) -> compare::Expectation<'a> {
    compare::Expectation {
        selector,
        cut: 6,
        store_id: &STORE,
        path,
    }
}

fn observed(answer: &Answer, selection: Selection, cut: u64, path: &str) -> SearchAnswer {
    SearchAnswer {
        cut_sequence: cut,
        store_id: STORE,
        branch: "main".into(),
        selector: selection.canonical(),
        terms: answer.terms.clone(),
        path: path.into(),
        documents: answer.documents,
        tokens: answer.tokens,
        total_hits: answer.hits.len() as u64,
        items: answer
            .hits
            .iter()
            .map(|hit| Item {
                version: model::expected_item(hit)["version"].clone(),
                numerator: hit.numerator,
                denominator: hit.denominator,
            })
            .collect(),
        next: None,
        examined: 1,
        decoded_bytes: 16,
    }
}

fn test_session() -> Session {
    let artifact = |name: &str| Artifact {
        path: name.into(),
        sha256: "0".repeat(64),
        bytes: 1,
    };
    Session::new(artifact("bin"), artifact("plan"), "generated".into(), false)
}

#[test]
fn tokenization_is_unicode_and_case_folded() {
    assert_eq!(
        model::tokenize("café, CAFÉ; naïve"),
        vec!["café", "café", "naïve"]
    );
    assert_eq!(model::query_terms("Red red BLUE!"), vec!["blue", "red"]);
    assert!(model::query_terms("!!!").is_empty());
}

#[test]
fn builtin_prefix_selection_counts_are_stable() {
    let plan = plan::fixture();
    let model = model::replay(&plan, 6).unwrap();
    assert_eq!(model.head, 6);
    assert_eq!(model.versions.len(), 18);

    let selected = model::select(&model, 6, Selection::Latest).unwrap();
    assert_eq!(selected.len(), 10);
    assert!(!selected.iter().any(|version| version.entity == "e10"));
    assert!(!selected.iter().any(|version| version.entity == "e12"));
    assert!(selected.iter().any(|version| version.entity == "e03"));

    let oldest = model::select(&model, 6, Selection::Oldest).unwrap();
    assert_eq!(oldest.len(), 12);
    let all = model::select(&model, 6, Selection::All).unwrap();
    assert_eq!(all.len(), 15);
    let event_100 = model::select(&model, 6, Selection::EventTime(100)).unwrap();
    assert_eq!(event_100.len(), 4);
    let event_300 = model::select(&model, 6, Selection::EventTime(300)).unwrap();
    assert_eq!(event_300.len(), 9);
    let exact_tombstone = model::select(
        &model,
        6,
        Selection::Exact(model::VersionId {
            transaction: 5,
            ordinal: 0,
        }),
    )
    .unwrap();
    assert!(exact_tombstone.is_empty());
}

#[test]
fn expected_scores_are_unreduced_rationals() {
    let plan = plan::fixture();
    let red = model::answer(&plan, "red", Selection::Latest, 6).unwrap();
    assert_eq!(red.documents, 10);
    assert_eq!(red.tokens, 26);
    let entities: Vec<&str> = red
        .hits
        .iter()
        .map(|hit| hit.version.entity.as_str())
        .collect();
    assert_eq!(entities, vec!["e04", "e09", "e01", "e05", "e08"]);
    assert_eq!((red.hits[0].numerator, red.hits[0].denominator), (208, 324));
    assert_eq!((red.hits[1].numerator, red.hits[1].denominator), (104, 190));
    for hit in &red.hits[2..] {
        assert_eq!((hit.numerator, hit.denominator), (104, 220));
    }

    let quasar = model::answer(&plan, "quasar", Selection::Latest, 6).unwrap();
    let tied: Vec<&str> = quasar
        .hits
        .iter()
        .map(|hit| hit.version.entity.as_str())
        .collect();
    assert_eq!(tied, vec!["e04", "e06", "e07"]);
    assert!(
        quasar
            .hits
            .iter()
            .all(|hit| hit.numerator == 104 && hit.denominator == 220)
    );

    let and = model::answer(&plan, "red blue", Selection::Latest, 6).unwrap();
    assert_eq!(and.hits.len(), 1);
    assert_eq!(and.hits[0].version.entity, "e05");

    let all = model::answer(&plan, "red", Selection::All, 6).unwrap();
    assert_eq!(all.documents, 15);
    assert_eq!(all.tokens, 30);
    let e08: Vec<u64> = all
        .hits
        .iter()
        .filter(|hit| hit.version.entity == "e08")
        .map(|hit| hit.version.id.transaction)
        .collect();
    assert_eq!(e08, vec![3, 6]);
}

#[test]
fn empty_and_absent_queries_return_no_hits() {
    let plan = plan::fixture();
    let absent = model::answer(&plan, "zebra", Selection::Latest, 6).unwrap();
    assert_eq!(absent.documents, 10);
    assert!(absent.hits.is_empty());
    let empty = model::answer(&plan, "   ", Selection::Latest, 6).unwrap();
    assert!(empty.terms.is_empty());
    assert!(empty.hits.is_empty());
}

#[test]
fn selection_precedes_matching() {
    let plan = Plan {
        schema: plan::SCHEMA.into(),
        documents: vec![
            plan::DocumentSpec {
                label: "a".into(),
                text: "red".into(),
            },
            plan::DocumentSpec {
                label: "b".into(),
                text: "green".into(),
            },
        ],
        commits: vec![
            plan::CommitSpec {
                request: "r1".into(),
                mutations: vec![plan::MutationSpec {
                    entity: "a".into(),
                    op: Op::Put,
                    event_time: None,
                    text: None,
                    reason: None,
                }],
            },
            plan::CommitSpec {
                request: "r2".into(),
                mutations: vec![plan::MutationSpec {
                    entity: "a".into(),
                    op: Op::Put,
                    event_time: None,
                    text: Some("blue".into()),
                    reason: None,
                }],
            },
        ],
        index_after: 1,
        queries: Vec::new(),
    };
    let latest = model::answer(&plan, "red", Selection::Latest, 2).unwrap();
    assert_eq!(latest.documents, 1);
    assert!(latest.hits.is_empty());
    let all = model::answer(&plan, "red", Selection::All, 2).unwrap();
    assert_eq!(all.hits.len(), 1);
    assert_eq!(all.hits[0].version.id.transaction, 1);
}

#[test]
fn point_and_history_keep_tombstones_and_restores() {
    let plan = plan::fixture();
    let model = model::replay(&plan, 6).unwrap();
    let latest = model::point(&model, 6, "e10", Selection::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(
        latest.id,
        model::VersionId {
            transaction: 4,
            ordinal: 0
        }
    );
    assert!(latest.operation.is_delete());
    let restored = model::point(&model, 6, "e08", Selection::Latest)
        .unwrap()
        .unwrap();
    assert_eq!(
        restored.id,
        model::VersionId {
            transaction: 6,
            ordinal: 0
        }
    );
    assert_eq!(restored.operation.payload(), Some("red fox restored"));
    assert_eq!(model::history(&model, 6, "e08").unwrap().len(), 3);
}

#[test]
fn falsified_search_answers_are_rejected() {
    let plan = plan::fixture();
    let expected = model::answer(&plan, "red", Selection::Latest, 6).unwrap();
    let good = observed(&expected, Selection::Latest, 6, "index");
    assert!(compare::compare(&expected, &good, &expectation("latest", Some("index"))).is_empty());

    let mut wrong_score = good.clone();
    wrong_score.items[0].numerator += 1;
    assert!(
        !compare::compare(
            &expected,
            &wrong_score,
            &expectation("latest", Some("index"))
        )
        .is_empty()
    );

    let mut swapped = good.clone();
    swapped.items.swap(0, 1);
    assert!(
        !compare::compare(&expected, &swapped, &expectation("latest", Some("index"))).is_empty()
    );

    let mut wrong_path = good.clone();
    wrong_path.path = "scan".into();
    assert!(
        !compare::compare(
            &expected,
            &wrong_path,
            &expectation("latest", Some("index"))
        )
        .is_empty()
    );

    let mut wrong_docs = good.clone();
    wrong_docs.documents += 1;
    assert!(
        !compare::compare(
            &expected,
            &wrong_docs,
            &expectation("latest", Some("index"))
        )
        .is_empty()
    );

    let mut truncated = good;
    truncated.items.pop();
    truncated.total_hits -= 1;
    assert!(
        !compare::compare(&expected, &truncated, &expectation("latest", Some("index"))).is_empty()
    );
}

#[test]
fn pagination_checks_prefix_and_cursor() {
    let plan = plan::fixture();
    let expected = model::answer(&plan, "red", Selection::Latest, 6).unwrap();
    let full = observed(&expected, Selection::Latest, 6, "index");
    let mut page = full.clone();
    page.items = full.items[..2].to_vec();
    page.next = Some("cursor-1".into());
    assert!(
        compare::compare_page(
            &expected,
            &page,
            &expectation("latest", Some("index")),
            0,
            2
        )
        .is_empty()
    );
    let mut missing_cursor = page.clone();
    missing_cursor.next = None;
    assert!(
        !compare::compare_page(
            &expected,
            &missing_cursor,
            &expectation("latest", Some("index")),
            0,
            2
        )
        .is_empty()
    );
    let mut wrong_offset = page;
    wrong_offset.items = full.items[1..3].to_vec();
    assert!(
        !compare::compare_page(
            &expected,
            &wrong_offset,
            &expectation("latest", Some("index")),
            2,
            2
        )
        .is_empty()
    );
}

#[test]
fn builtin_fixture_covers_the_required_cases() {
    let plan = plan::fixture();
    plan::validate(&plan).unwrap();
    let mut deletes = 0;
    let mut restores = 0;
    let mut empty = 0;
    let mut pinned = 0;
    let mut event_time = 0;
    let mut all = 0;
    let mut late = 0;
    for document in &plan.documents {
        if document.text.is_empty() {
            empty += 1;
        }
    }
    for commit in &plan.commits {
        for mutation in &commit.mutations {
            match mutation.op {
                Op::Delete => deletes += 1,
                Op::Restore => restores += 1,
                Op::Put => {}
            }
        }
    }
    for query in &plan.queries {
        if query.at.is_some() {
            pinned += 1;
        }
        match query.selector.kind {
            SelectorKind::EventTime => event_time += 1,
            SelectorKind::All => all += 1,
            _ => {}
        }
        if query.phase == Phase::Late {
            late += 1;
        }
    }
    assert_eq!(
        (deletes, restores, empty, pinned, event_time, all, late),
        (4, 1, 1, 2, 2, 2, 2)
    );
    assert_eq!(plan.index_after, 6);
    for query in &plan.queries {
        let prepared = plan.commits.len();
        assert!(query.label.len() <= plan::MAX_LABEL_BYTES);
        assert!(prepared <= plan::MAX_COMMITS);
    }
}

#[test]
fn plan_validation_rejects_bad_generated_inputs() {
    let good = plan::fixture();
    plan::validate(&good).unwrap();

    let mut unknown = serde_json::to_value(&good).unwrap();
    unknown["injected"] = serde_json::json!("no");
    assert!(serde_json::from_value::<Plan>(unknown).is_err());

    let mut oversized = good.clone();
    oversized.documents[0].text = "x".repeat(plan::MAX_TEXT_BYTES + 1);
    assert!(plan::validate(&oversized).is_err());

    let mut bad_ordinal = good.clone();
    bad_ordinal.queries[11].selector.ordinal = Some(99);
    assert!(plan::validate(&bad_ordinal).is_err());

    let mut dash = good.clone();
    dash.queries[0].text = "-red".into();
    assert!(plan::validate(&dash).is_err());

    let mut duplicate = good.clone();
    duplicate.commits[1].request = duplicate.commits[0].request.clone();
    assert!(plan::validate(&duplicate).is_err());

    let mut no_late = good.clone();
    no_late
        .queries
        .retain(|query| query.phase == Phase::Initial);
    assert!(plan::validate(&no_late).is_err());

    let mut tail_pin = good.clone();
    tail_pin.queries[0].at = Some("r07".into());
    assert!(plan::validate(&tail_pin).is_err());
}

#[test]
fn replay_rejects_impossible_restore_and_duplicate_entity() {
    let mut plan = plan::fixture();
    plan.commits[6].mutations[0] = plan::MutationSpec {
        entity: "e13".into(),
        op: Op::Restore,
        event_time: None,
        text: Some("restore".into()),
        reason: None,
    };
    assert!(model::replay(&plan, plan.commits.len()).is_err());

    let mut duplicate = plan::fixture();
    duplicate.commits[1].mutations.push(plan::MutationSpec {
        entity: "e06".into(),
        op: Op::Put,
        event_time: None,
        text: None,
        reason: None,
    });
    assert!(model::replay(&duplicate, duplicate.commits.len()).is_err());
}

#[test]
fn report_status_fails_on_a_failed_or_unchecked_check() {
    let mut session = test_session();
    session.record("a", "test", true, "ok".into());
    assert_eq!(session.finish().status, "passed");

    let mut session = test_session();
    session.record("a", "test", true, "ok".into());
    session.record("b", "test", false, "bad".into());
    let report = session.finish();
    assert_eq!(report.status, "failed");
    assert_eq!(report.counts.failed, 1);

    let mut session = test_session();
    session.unchecked("c", "test", "missing".into());
    assert_eq!(session.finish().status, "failed");
}

#[test]
fn process_boundaries_reject_bare_names_and_non_executable_binaries() {
    assert!(matches!(
        process::trusted_binary("qoredb"),
        Err(GoalError::Invalid(_))
    ));
    let inert = tempfile::NamedTempFile::new().unwrap();
    assert!(process::trusted_binary(inert.path().to_str().unwrap()).is_err());
}

#[test]
fn sha256_file_matches_a_known_digest() {
    let file = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(file.path(), b"abc").unwrap();
    let (digest, bytes) = process::sha256_file(file.path()).unwrap();
    assert_eq!(bytes, 3);
    assert_eq!(
        digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}
