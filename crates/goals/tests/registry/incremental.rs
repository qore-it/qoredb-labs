use qoredb_goals::{
    AssessmentOutcome,
    registry::{Action, EMPTY},
};

use crate::support::{Fixture, api_inspect, build_release, event, failure, pin, rev, reviewed};

#[test]
fn feeds_filter_incrementally_with_since_and_since_event() {
    let mut fixture = Fixture::new();
    let source_one = fixture.register_source("labs", &rev('a'), "src-feed-one");
    let source_two = fixture.register_source("labs-next", &rev('b'), "src-feed-two");
    fixture.register_source("labs-third", &rev('c'), "src-feed-three");

    let mut at = 100;
    build_release(
        &mut fixture,
        "r1",
        &source_one,
        &rev('a'),
        &mut at,
        "r1-feed",
    );
    fixture.record_ok(event(
        "r1",
        &source_one,
        at,
        "r1-feed-review",
        reviewed(AssessmentOutcome::EligibleForReview),
    ));
    fixture.record_ok(event(
        "r1",
        &source_one,
        at + 10,
        "r1-feed-approval",
        Action::Approved,
    ));
    fixture.record_ok(event(
        "r1",
        &source_one,
        at + 20,
        "r1-feed-deploy",
        Action::Deployed,
    ));

    let full = fixture.inspect();
    assert_eq!(full.sources.total, 3);
    assert_eq!(full.sources.head, fixture.source_head);
    assert_eq!(full.sources.entries.len(), 3);
    let source_pins: Vec<String> = full
        .sources
        .entries
        .iter()
        .map(|entry| entry.sha256.clone())
        .collect();
    assert_eq!(
        source_pins,
        vec![source_one.clone(), source_two, fixture.source_head.clone()]
    );
    let events = full.events.as_ref().unwrap();
    assert_eq!(events.total, 4);
    assert_eq!(events.head, fixture.history_head);
    assert_eq!(events.entries.len(), 4);
    let event_pins: Vec<String> = events
        .entries
        .iter()
        .map(|entry| entry.sha256.clone())
        .collect();
    assert_eq!(
        full.production.as_ref().unwrap().active.as_deref(),
        Some("r1")
    );

    let filtered = fixture
        .inspect_filtered(Some(&source_pins[0]), None)
        .unwrap();
    assert_eq!(filtered.sources.total, 3);
    assert_eq!(filtered.sources.head, fixture.source_head);
    let sequences: Vec<u64> = filtered
        .sources
        .entries
        .iter()
        .map(|entry| entry.sequence)
        .collect();
    assert_eq!(sequences, vec![2, 3]);
    let filtered_events = filtered.events.as_ref().unwrap();
    assert_eq!(filtered_events.total, 4);
    assert_eq!(filtered_events.entries.len(), 4);
    assert_eq!(filtered.production.unwrap().active.as_deref(), Some("r1"));

    let filtered = fixture
        .inspect_filtered(Some(&source_pins[1]), None)
        .unwrap();
    assert_eq!(filtered.sources.entries.len(), 1);
    assert_eq!(filtered.sources.entries[0].sequence, 3);
    assert_eq!(filtered.sources.entries[0].sha256, source_pins[2]);

    let filtered = fixture
        .inspect_filtered(Some(&source_pins[2]), None)
        .unwrap();
    assert_eq!(filtered.sources.total, 3);
    assert!(filtered.sources.entries.is_empty());
    assert_eq!(filtered.sources.head, fixture.source_head);

    let filtered = fixture.inspect_filtered(Some(EMPTY), None).unwrap();
    assert_eq!(filtered.sources.entries.len(), 3);
    let filtered = fixture.inspect_filtered(None, None).unwrap();
    assert_eq!(filtered.sources.entries.len(), 3);

    let filtered = fixture
        .inspect_filtered(None, Some(&event_pins[1]))
        .unwrap();
    let event_sequences: Vec<u64> = filtered
        .events
        .as_ref()
        .unwrap()
        .entries
        .iter()
        .map(|entry| entry.sequence)
        .collect();
    assert_eq!(event_sequences, vec![3, 4]);
    assert_eq!(filtered.events.as_ref().unwrap().total, 4);
    assert_eq!(filtered.events.as_ref().unwrap().head, fixture.history_head);
    assert_eq!(filtered.sources.entries.len(), 3);
    assert_eq!(filtered.production.unwrap().active.as_deref(), Some("r1"));

    let filtered = fixture
        .inspect_filtered(None, Some(&event_pins[3]))
        .unwrap();
    assert_eq!(filtered.events.as_ref().unwrap().total, 4);
    assert_eq!(filtered.events.as_ref().unwrap().head, fixture.history_head);
    assert!(filtered.events.as_ref().unwrap().entries.is_empty());

    let filtered = fixture.inspect_filtered(None, Some(EMPTY)).unwrap();
    assert_eq!(filtered.events.as_ref().unwrap().entries.len(), 4);

    let unknown = pin("missing-feed-pin");
    for (since, since_event) in [
        (Some(unknown.as_str()), None),
        (None, Some(unknown.as_str())),
        (Some(event_pins[0].as_str()), None),
        (None, Some(source_pins[0].as_str())),
    ] {
        let error = failure(fixture.inspect_filtered(since, since_event)).to_string();
        assert!(
            error.contains("pinned history is not a prefix"),
            "{since:?} {since_event:?}: {error}"
        );
    }

    let sources_only = api_inspect(&fixture.registry, None, Some(&source_pins[0]), None).unwrap();
    assert_eq!(sources_only.sources.total, 3);
    assert_eq!(sources_only.sources.head, fixture.source_head);
    assert_eq!(sources_only.sources.entries.len(), 2);
    assert!(sources_only.events.is_none());
    assert!(sources_only.production.is_none());

    let error = failure(api_inspect(&fixture.registry, None, None, Some(EMPTY))).to_string();
    assert!(error.contains("--since-event requires --history"));
}
