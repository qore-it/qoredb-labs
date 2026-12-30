//! Logical multi-member transactions, policy fences, stale handles, oracle and teardown.

use super::codec::Ordinal;
use super::format::{Format, Record};
use super::oracle::{OracleReport, verify};
use super::pages::{node_path, write_fresh};
use super::scenario::{Run, expected_pin, segment_records};
use super::scenario_growth::GrowthState;
use super::schema::{DOMAIN, Pin, Policy, Refusal, Token};
use super::store::Store;
use super::tree::NodeAddr;
use serde_json::Value;
use std::fs;
use std::path::Path;

pub struct CheckInput {
    pub readers: GrowthState,
    pub pin: Pin,
    pub saved_cursor: Vec<u8>,
}

pub struct CheckOutput {
    pub pre_teardown_oracle: OracleReport,
    pub teardown_oracle: OracleReport,
    pub pre_teardown_readers: Vec<Value>,
    pub selected_unit: String,
}

fn check_full_record(run: &mut Run, returned: &Record, expected: &Record) {
    assert_eq!(returned.seq, expected.seq);
    assert_eq!(returned.request, expected.request);
    assert_eq!(returned.intent, expected.intent);
    assert_eq!(returned.members.len(), 3);
    assert_eq!(returned.members, expected.members);
    run.checks.multi_member_records_checked += 1;
}

pub fn run(run: &mut Run, root: &Path, all: &[Record], input: CheckInput) -> CheckOutput {
    let pin = input.pin;
    let r1 = input.readers.r1;
    let r2 = input.readers.r2;
    let r3 = input.readers.r3;
    let abandoned = input.readers.abandoned;

    // Valid tokens inside storage units return one whole multi-member Record.
    let saved_initial = Token::decode(&input.saved_cursor).expect("decode saved cursor");
    assert_eq!(saved_initial.next_seq, Ordinal(1));
    let (record_one, next_one) = run
        .store
        .resume_transaction(&saved_initial)
        .expect("within-unit token resumes whole record");
    assert_eq!(record_one.len(), 1);
    check_full_record(run, &record_one[0], &all[1]);
    assert_eq!(next_one.next_seq, Ordinal(2));
    run.checks.logical_cursor_resumes += 1;
    run.checks.within_unit_token_checks += 1;
    let (record_two, next_two) = run
        .store
        .resume_transaction(&next_one)
        .expect("second within-unit token resumes whole record");
    assert_eq!(record_two.len(), 1);
    check_full_record(run, &record_two[0], &all[2]);
    assert_eq!(next_two.next_seq, Ordinal(3));
    run.checks.logical_cursor_resumes += 1;
    run.checks.within_unit_token_checks += 1;
    let (record_three, next_three) = run
        .store
        .resume_transaction(&next_two)
        .expect("unit-boundary next record still releases whole");
    assert_eq!(record_three.len(), 1);
    check_full_record(run, &record_three[0], &all[3]);
    assert_eq!(next_three.next_seq, Ordinal(4));
    run.checks.logical_cursor_resumes += 1;

    // Save cursor inside the first added segment (record 4), not at a boundary.
    let persistent_cursor = Token {
        domain: DOMAIN.to_owned(),
        next_seq: Ordinal(4),
    };
    run.store
        .set_pins(vec![pin.clone()], persistent_cursor.clone())
        .expect("save cursor inside first added segment");
    let saved_cursor = persistent_cursor.encode();
    let (first, first_next) = run
        .store
        .resume_transaction(&persistent_cursor)
        .expect("saved cursor inside added segment");
    assert_eq!(first.len(), 1);
    check_full_record(run, &first[0], &all[4]);
    assert_eq!(first[0].request, "pl-req-0004");
    assert_eq!(first_next.next_seq, Ordinal(5));
    run.checks.logical_cursor_resumes += 1;
    run.checks.within_unit_token_checks += 1;

    // Lose the ACK across another reopen, then redeliver the whole Record.
    run.reopen("after-lost-ack");
    let persisted = Token::decode(&saved_cursor).expect("decode persisted cursor");
    assert_eq!(run.store.state.cursor, persisted);
    let (redelivered, redelivered_next) = run
        .store
        .resume_transaction(&persisted)
        .expect("redeliver multi-member record after reopen");
    assert_eq!(redelivered, first);
    assert_eq!(redelivered_next, first_next);
    assert_eq!(redelivered.len(), 1);
    check_full_record(run, &redelivered[0], &all[4]);
    run.checks.logical_cursor_resumes += 1;
    run.checks.transaction_redeliveries += 1;
    run.checks.transaction_members_redelivered += redelivered[0].members.len() as u64;
    run.store.work.transaction_redeliveries += 1;
    run.store.work.transaction_members_redelivered += redelivered[0].members.len() as u64;

    let mut token = redelivered_next;
    let mut replayed = 1u64;
    while token.next_seq < run.store.state.root.head() {
        let (batch, next) = run
            .store
            .resume_transaction(&token)
            .expect("cursor resumes one whole record");
        assert_eq!(batch.len(), 1);
        let seq = usize::try_from(token.next_seq.0).expect("seq index");
        check_full_record(run, &batch[0], &all[seq]);
        assert_eq!(batch[0].request, format!("pl-req-{seq:04}"));
        replayed += 1;
        run.checks.logical_cursor_resumes += 1;
        token = next;
    }
    assert_eq!(replayed, 191);
    let (empty, next) = run
        .store
        .resume_transaction(&token)
        .expect("caught up cursor");
    assert!(empty.is_empty());
    assert_eq!(next, token);
    run.checks.caught_up_checks += 1;
    let head = run.store.state.root.head();
    let stale = Token {
        domain: DOMAIN.to_owned(),
        next_seq: Ordinal(head.0 + 1),
    };
    assert!(matches!(
        run.store.resume_transaction(&stale),
        Err(Refusal::StaleToken)
    ));
    run.checks.stale_token_checks += 1;
    let foreign = Token {
        domain: "foreign-domain".to_owned(),
        next_seq: Ordinal(0),
    };
    assert!(matches!(
        run.store.resume_transaction(&foreign),
        Err(Refusal::ForeignToken)
    ));
    run.checks.foreign_token_checks += 1;

    let early = run
        .store
        .view_through(&pin)
        .expect("earliest logical pin under current selector");
    assert_eq!(early, expected_pin(all, 2));
    run.checks.logical_pin_checks += 1;

    // Current erasure and denial apply to old borrows and new copies.
    let mut policy = Policy::default();
    policy.erased_seqs.insert(13);
    run.store
        .set_policy(policy.clone())
        .expect("set erasure policy");
    assert!(matches!(
        run.store.read_handle_record(r2, Ordinal(13)),
        Err(Refusal::NotRetained(13))
    ));
    run.checks.policy_erasure_refusals += 1;
    run.checks.old_borrow_stale_disclosure_refusals += 1;
    assert!(matches!(
        run.store.view_through(&Pin {
            domain: DOMAIN.to_owned(),
            through: Ordinal(14),
        }),
        Err(Refusal::NotRetained(13))
    ));
    run.checks.policy_erasure_refusals += 1;
    assert!(matches!(
        run.store.resume_transaction(&Token {
            domain: DOMAIN.to_owned(),
            next_seq: Ordinal(13),
        }),
        Err(Refusal::NotRetained(13))
    ));
    run.checks.whole_release_policy_refusals += 1;
    let (before_erase, before_next) = run
        .store
        .resume_transaction(&Token {
            domain: DOMAIN.to_owned(),
            next_seq: Ordinal(12),
        })
        .expect("record before erased neighbor still releases whole");
    assert_eq!(before_next.next_seq, Ordinal(13));
    check_full_record(run, &before_erase[0], &all[12]);
    let fresh = run.acquire(4, "reader-after-policy");
    assert!(matches!(
        run.store.read_handle_record(fresh.handle, Ordinal(13)),
        Err(Refusal::NotRetained(13))
    ));
    run.checks.policy_erasure_refusals += 1;

    policy.denied_keys.insert("k4b".to_owned());
    run.store
        .set_policy(policy)
        .expect("add member denial policy");
    assert!(matches!(
        run.store.read_handle_record(r2, Ordinal(14)),
        Err(Refusal::Denied(_))
    ));
    run.checks.policy_denial_refusals += 1;
    run.checks.old_borrow_stale_disclosure_refusals += 1;
    assert!(matches!(
        run.store.read_handle_record(fresh.handle, Ordinal(14)),
        Err(Refusal::Denied(_))
    ));
    run.checks.policy_denial_refusals += 1;
    let unaffected = run
        .store
        .read_handle_record(r3, Ordinal(48))
        .expect("independent subtree old borrow remains readable");
    check_full_record(run, &unaffected, &all[48]);
    run.checks.independent_subtree_policy_checks += 1;
    let neighbor_view = run.store.view_through(&Pin {
        domain: DOMAIN.to_owned(),
        through: Ordinal(4),
    });
    assert_eq!(
        neighbor_view.expect("unaffected neighbor-record view"),
        expected_pin(all, 4)
    );
    run.checks.independent_subtree_policy_checks += 1;
    assert!(matches!(
        run.store.view_through(&Pin {
            domain: DOMAIN.to_owned(),
            through: Ordinal(5),
        }),
        Err(Refusal::Denied(_))
    ));
    run.checks.policy_denial_refusals += 1;
    // One denied member refuses the whole multi-member record release.
    assert!(matches!(
        run.store.resume_transaction(&Token {
            domain: DOMAIN.to_owned(),
            next_seq: Ordinal(4),
        }),
        Err(Refusal::Denied(_))
    ));
    run.checks.whole_release_policy_refusals += 1;
    assert!(run.release(fresh.handle).existed);

    // Missing and corrupt selected bytes refuse; old borrow cannot disclose.
    let selected_unit = run.units[10].path.clone();
    let unit_bytes = fs::read(root.join(&selected_unit)).expect("selected unit bytes");
    fs::remove_file(root.join(&selected_unit)).expect("remove selected unit");
    assert!(matches!(
        run.store.acquire_path(Ordinal(10), "missing-selected"),
        Err(Refusal::MissingSelectedFile(ref path)) if path == &selected_unit
    ));
    run.checks.missing_selected_refusals += 1;
    fs::write(root.join(&selected_unit), &unit_bytes).expect("restore selected unit");
    let mut corrupt = unit_bytes.clone();
    let last = corrupt.len() - 1;
    corrupt[last] ^= 0x01;
    fs::write(root.join(&selected_unit), &corrupt).expect("corrupt selected unit");
    assert!(matches!(
        run.store.acquire_path(Ordinal(10), "corrupt-selected"),
        Err(Refusal::DigestMismatch)
    ));
    run.checks.corrupt_selected_refusals += 1;
    fs::write(root.join(&selected_unit), &unit_bytes).expect("restore selected unit");

    // Stalled old handle: own acquired path works, unprotected edges refuse.
    let stale_record = run
        .store
        .read_handle_record(r1, Ordinal(0))
        .expect("old handle reads its leased path");
    check_full_record(run, &stale_record, &all[0]);
    assert!(matches!(
        run.store.read_handle_record(r1, Ordinal(3)),
        Err(Refusal::UnleasedEdge(_))
    ));
    run.checks.unleased_edge_refusals += 1;
    let current_root = &run.store.state.root;
    let current_root_addr = NodeAddr {
        path: current_root.root_path.clone(),
        digest: current_root.root_digest,
        bytes: current_root.root_bytes,
        level: current_root.height,
        prefix: Ordinal::ZERO,
    };
    assert!(matches!(
        run.store.read_handle_node(r1, &current_root_addr),
        Err(Refusal::UnleasedEdge(_))
    ));
    run.checks.unleased_edge_refusals += 1;

    // Premature free counterexample: removing a leased page breaks the handle.
    let leased_old_unit = "units/u-0000-r1.v1";
    let leased_bytes = fs::read(root.join(leased_old_unit)).expect("leased old unit");
    fs::remove_file(root.join(leased_old_unit)).expect("simulate unsafe free");
    assert!(matches!(
        run.store.read_handle_record(r1, Ordinal(0)),
        Err(Refusal::MissingLeasePage(_))
    ));
    run.checks.premature_free_counterexamples += 1;
    fs::write(root.join(leased_old_unit), &leased_bytes).expect("restore leased page");
    let restored = run
        .store
        .read_handle_record(r1, Ordinal(0))
        .expect("restored leased page readable");
    check_full_record(run, &restored, &all[0]);

    // Copied-path overwrite guard.
    assert!(matches!(
        write_fresh(root, &selected_unit, b"overwrite-attempt"),
        Err(Refusal::Io(std::io::ErrorKind::AlreadyExists))
    ));
    assert_eq!(
        fs::read(root.join(&selected_unit)).expect("selected bytes intact"),
        unit_bytes
    );
    run.checks.copied_path_guard_refusals += 1;

    let pre_teardown_oracle = verify(root, all).expect("pre-teardown oracle");
    run.checks.pre_teardown_oracle_checks += 1;
    assert_eq!(pre_teardown_oracle.leased_unreachable_pages, 14);
    assert_eq!(pre_teardown_oracle.retired_pending, 14);
    assert_eq!(run.checks.retired_pages, 175);
    assert!(pre_teardown_oracle.reachable_pages > 0);
    let pre_teardown_readers = run.pre_teardown_readers();
    assert_eq!(pre_teardown_readers.len(), 4);

    // Teardown: release every reader including abandoned, drain retirement.
    for handle in [r2, r1, r3, abandoned] {
        let outcome = run.release(handle);
        assert!(outcome.existed);
        assert!(outcome.pages_released >= 2);
        assert_eq!(outcome.was_abandoned, handle == abandoned);
        let duplicate = run.release(handle);
        assert!(!duplicate.existed);
        run.checks.duplicate_release_checks += 1;
    }
    let retire = run.store.retire_due().expect("final retirement drain");
    run.checks.retired_pages += retire.deleted;
    assert_eq!(run.checks.retired_pages, 189);
    assert_eq!(run.store.state.leases_len(), 0);
    assert!(run.store.state.retired.is_empty());
    assert!(run.store.state.unselected.is_empty());
    let teardown_oracle = verify(root, all).expect("teardown oracle");
    run.checks.teardown_oracle_checks += 1;
    assert_eq!(teardown_oracle.leased_pages, 0);
    assert_eq!(teardown_oracle.retired_pending, 0);
    assert_eq!(teardown_oracle.unselected_pending, 0);
    assert_eq!(
        teardown_oracle.actual_files,
        teardown_oracle.reachable_pages
    );
    let early_after = run
        .store
        .view_through(&pin)
        .expect("logical pin after teardown");
    assert_eq!(early_after, expected_pin(all, 2));
    run.checks.logical_pin_checks += 1;

    // Guard copied node path on a fresh small tree.
    let guard_dir = tempfile::tempdir().expect("guard tempdir");
    let guard_root = guard_dir.path();
    let (mut guard_store, _, _) = Store::create(
        guard_root,
        DOMAIN,
        Format::V1,
        "units/u-0000-r1.v1",
        &segment_records(all, 0),
    )
    .expect("guard create");
    let next_rev = guard_store.state.root.revision + 1;
    let collision = node_path(next_rev, 1, Ordinal::ZERO);
    write_fresh(guard_root, &collision, b"unselected-copy").expect("sentinel");
    let (guard_outcome, _, _) = guard_store
        .full_update(
            Ordinal(1),
            Format::V2,
            &format!("units/u-0001-r{next_rev}.v2"),
            &segment_records(all, 1),
        )
        .expect("guard update");
    assert_eq!(guard_outcome.candidate.root_path, format!("{collision}.1"));
    assert_eq!(
        fs::read(guard_root.join(&collision)).expect("sentinel intact"),
        b"unselected-copy"
    );
    run.checks.copied_node_suffix_guard += 1;

    // Bounded staged files: fill the pending cap, cleanup, then retry.
    for attempt in 0..6u32 {
        let path = format!("units/u-0002-r3-{attempt}.v2");
        guard_store
            .stage_update(Ordinal(2), Format::V2, &path, &segment_records(all, 2))
            .expect("stage within pending cap");
    }
    assert_eq!(
        guard_store.state.unselected.len(),
        super::schema::MAX_PENDING_UNSELECTED_FILES
    );
    let root_before = guard_store.state.root.clone();
    assert!(matches!(
        guard_store.stage_update(
            Ordinal(2),
            Format::V2,
            "units/u-0002-r3-over.v2",
            &segment_records(all, 2),
        ),
        Err(Refusal::PendingBudgetFull)
    ));
    assert_eq!(guard_store.state.root, root_before);
    run.checks.pending_cap_refusals += 1;
    let cleaned = guard_store
        .collect_unselected()
        .expect("clean pending staged pages before retry");
    assert_eq!(
        cleaned.deleted as usize,
        super::schema::MAX_PENDING_UNSELECTED_FILES
    );
    assert_eq!(cleaned.remaining, 0);
    run.checks.stage_cleanup_before_retry += 1;
    let staged = guard_store
        .stage_update(
            Ordinal(2),
            Format::V2,
            "units/u-0002-r3-retry.v2",
            &segment_records(all, 2),
        )
        .expect("retry after checked cleanup");
    let selected = guard_store
        .select_update(staged)
        .expect("select retried update");
    assert_eq!(selected.candidate.segments, 3);
    assert_eq!(guard_store.state.root.revision, 3);

    CheckOutput {
        pre_teardown_oracle,
        teardown_oracle,
        pre_teardown_readers,
        selected_unit,
    }
}
