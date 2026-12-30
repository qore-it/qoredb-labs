//! Scenario orchestration and final compact report value.

use super::codec::Ordinal;
use super::format::Format;
use super::scenario::{Run, ScenarioResult, records, segment_records};
use super::scenario_checks::{self, CheckInput};
use super::scenario_growth;
use super::schema::{DOMAIN, MAX_LIVE_BORROWS, Pin, Token};
use super::store::Store;
use serde_json::json;

pub fn run() -> ScenarioResult {
    let all = records();
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let (store, initial_pages, entry0) = Store::create(
        root,
        DOMAIN,
        Format::V1,
        "units/u-0000-r1.v1",
        &segment_records(&all, 0),
    )
    .expect("create initial tree");
    let mut run = Run::create(root, store, initial_pages, entry0);
    let pin = Pin {
        domain: DOMAIN.to_owned(),
        through: Ordinal(2),
    };
    let cursor = Token {
        domain: DOMAIN.to_owned(),
        next_seq: Ordinal(1),
    };
    run.store
        .set_pins(vec![pin.clone()], cursor.clone())
        .expect("save logical pin and cursor");
    let saved_cursor = cursor.encode();
    run.reopen("initial-pin-cursor");

    let r1 = run.acquire(0, "reader-r1-stalled");
    assert_eq!((r1.revision, r1.pages), (1, 2));
    run.reopen("after-first-reader");

    let readers = scenario_growth::run(&mut run, root, &all, r1.handle);
    let checked = scenario_checks::run(
        &mut run,
        root,
        &all,
        CheckInput {
            readers,
            pin: pin.clone(),
            saved_cursor,
        },
    );

    let mut total_work = run.accumulated.clone();
    total_work.add(&run.store.work);
    let state = run.store.state.clone();
    let restart_count = run.checks.reopens;
    let checks = run.checks;
    let events = run.events;
    let spans = run.spans;
    let restart_states = run.restart_states;
    let height_changes = run.height_changes;
    let flat_cumulative = run.flat_cumulative;
    let data_cumulative = run.data_cumulative;
    let query_work = run.query_work;
    let pre_teardown_oracle = checked.pre_teardown_oracle;
    let teardown_oracle = checked.teardown_oracle;
    let pre_teardown_json =
        serde_json::to_value(&pre_teardown_oracle).expect("pre-teardown oracle json");
    let teardown_json = serde_json::to_value(&teardown_oracle).expect("teardown oracle json");
    let crossed_attempts = readers.crossed_attempts;
    let crossed_revision = readers.crossed_revision;
    let selected_unit = checked.selected_unit;
    let pre_teardown_readers = checked.pre_teardown_readers;

    let value = json!({
        "model": {
            "domain": DOMAIN,
            "records": all.len(),
            "segments": state.root.segments,
            "revision": state.root.revision,
            "height": state.root.height,
            "radix": super::tree::RADIX,
            "replacements": checks.replacements,
            "height_changes": height_changes,
            "pins": state.pins.iter().map(|p| json!({"through": p.through.0})).collect::<Vec<_>>(),
            "cursor_next": state.cursor.next_seq.0,
            "policy": state.policy
        },
        "checks": checks,
        "work": total_work,
        "query_work": query_work,
        "restart": {
            "reopens": checks.reopens,
            "states": restart_states,
            "state_persisted": true,
            "state_bytes_written": total_work.state_bytes_written,
            "state_bytes_read": total_work.state_bytes_read
        },
        "pre_teardown_readers": pre_teardown_readers,
        "oracle": {
            "pre_teardown": pre_teardown_json,
            "teardown": teardown_json,
            "teardown_clean": teardown_oracle.actual_files == teardown_oracle.reachable_pages,
            "independent": true,
            "pre_teardown_is_checkpoint_not_tracked_maximum": true
        },
        "counterexamples": {
            "premature_free": {
                "leased_page": "units/u-0000-r1.v1",
                "result": "MissingLeasePage",
                "restored_readable": true,
                "prevented_by": "page-keyed lease set"
            },
            "stale_acquisition": {
                "attempts": crossed_attempts,
                "restarted": true,
                "final_revision": crossed_revision
            },
            "stalled_handle_unprotected_edge": {
                "different_segment": "UnleasedEdge",
                "current_root_node": "UnleasedEdge"
            },
            "budget_full": {
                "limit": MAX_LIVE_BORROWS,
                "refusal": "BorrowBudgetFull",
                "duplicate_release_idempotent": true
            },
            "missing_selected_bytes": {
                "path": selected_unit,
                "result": "MissingSelectedFile",
                "not_absence": true
            },
            "old_borrow_stale_disclosure": {
                "erased_seq": 13,
                "erased_result": "NotRetained(13)",
                "denied_key": "k4b",
                "denied_result": "Denied(k4b)",
                "whole_multi_member_record_refused": true
            }
        },
        "event_count": events.len(),
        "reader_span_count": spans.len(),
        "flat_cumulative": flat_cumulative,
        "data_cumulative": data_cumulative
    });
    ScenarioResult {
        value,
        events,
        reader_spans: spans,
        pre_teardown_oracle,
        teardown_oracle,
        flat_cumulative,
        data_cumulative,
        total_work,
        checks,
        restarts: restart_count,
    }
}
