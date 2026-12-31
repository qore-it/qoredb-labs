use super::fixture::{
    Fixture, PRESENT_DECISIONS, SHARED_DECISION, commit_req, feed_digest, page, publish_binding,
    put, read_only, subscriber, verify_package,
};
use super::process::{STOPS, spawn_holder, spawn_publish};
use super::selection::{
    Observed, Opened, init_state, observe_restored, recover, scratch, select_local,
};
use super::wire::{
    Binding, Costs, POINTER_SCHEMA, Refusal, SELECTOR_SCHEMA, load_binding, lock_file,
    package_path, pointer_path, read_optional_binding, select_binding, selector_path, sync_dir,
};
use qoredb::backup::Report;
use qoredb::{Store, TransactionOutcome};
use std::fs::{self, File};
use std::path::Path;

pub struct InterruptionSummary {
    pub stops: usize,
    pub loss_restores: usize,
    pub local_new_retained_old: usize,
    pub synced_before_reply: usize,
    pub reply_after: usize,
    pub exposed_unselected_replies: usize,
    pub local_ahead_precedes_selection: usize,
    pub stale_refusals: usize,
    pub future_refusals: usize,
    pub reopened_before_reply: usize,
    pub reopened_after_reply: usize,
}

fn check_b_state(opened: &Opened, fixture: &Fixture) -> Observed {
    assert_eq!(opened.binding, fixture.bindings[1]);
    let observed = observe_restored(&opened.store, fixture);
    assert_eq!(observed.info, fixture.info_b);
    assert_eq!(observed.feed_sha256, fixture.feed_sha256);
    assert_eq!(observed.outcomes, fixture.outcomes_b);
    assert_eq!(observed.status, fixture.status_b);
    assert_eq!(observed.delivery, fixture.delivery_b);
    observed
}

pub fn interruption_checks(
    root: &Path,
    fixture: &Fixture,
    costs: &mut Costs,
) -> InterruptionSummary {
    let [b0, b1] = &fixture.bindings;
    let mut summary = InterruptionSummary {
        stops: 0,
        loss_restores: 0,
        local_new_retained_old: 0,
        synced_before_reply: 0,
        reply_after: 0,
        exposed_unselected_replies: 0,
        local_ahead_precedes_selection: 0,
        stale_refusals: 0,
        future_refusals: 0,
        reopened_before_reply: 0,
        reopened_after_reply: 0,
    };
    for stop in STOPS {
        let ws = scratch(root, &format!("interrupt-{stop}"), fixture, [true, true]);
        publish_binding(&ws, b0, costs);
        let pin = pin_reader(&ws, b0, costs).unwrap();
        let output = spawn_publish(&ws, b1, Some(stop));
        assert!(output.success, "{stop}: {}", output.stderr);
        let report = output.final_report();
        assert_eq!(report.stage, "publish");
        assert!(!report.busy, "{stop}");
        assert!(report.refusal.is_none(), "{stop}: {:?}", report.refusal);
        costs.add(&report.costs);
        let replied = report.replied;
        assert_eq!(output.replies.len(), usize::from(replied), "{stop}");
        if replied {
            assert_eq!(output.replies[0], *b1);
        }
        assert_eq!(replied, stop == "after_reply", "{stop}");

        let local = read_optional_binding(&pointer_path(&ws), POINTER_SCHEMA).unwrap();
        let selector = read_optional_binding(&selector_path(&ws), SELECTOR_SCHEMA).unwrap();
        let local_new = local.as_ref() == Some(b1);
        let selector_old = selector.as_ref() == Some(b0);
        let selector_new = selector.as_ref() == Some(b1);
        assert!(selector_old || selector_new, "{stop}");
        assert!(local.is_some(), "{stop}");
        if selector_new {
            assert!(local_new, "{stop}");
        }
        if replied {
            if !(selector_new && local_new) {
                summary.exposed_unselected_replies += 1;
            }
            assert!(selector_new && local_new, "{stop}");
        }
        if local_new && selector_old {
            summary.local_new_retained_old += 1;
            assert_eq!(select_local(&ws, costs).err(), Some("unselected-local"));
            if stop == "pointer_dir" {
                summary.local_ahead_precedes_selection += 1;
                assert!(!replied);
            }
        } else if selector_new {
            assert_eq!(select_local(&ws, costs).unwrap(), *b1);
        } else {
            assert_eq!(select_local(&ws, costs).unwrap(), *b0);
        }
        let selected = selector.clone().unwrap();
        let candidate = if selector_new { b1 } else { b0 };
        assert_eq!(select_binding(&selected, candidate), Ok(()));
        if selector_new {
            assert_eq!(select_binding(&selected, b0), Err("stale"));
            summary.stale_refusals += 1;
        } else {
            assert_eq!(select_binding(&selected, b1), Err("future"));
            summary.future_refusals += 1;
        }
        fs::remove_dir_all(ws.join("local")).unwrap();
        assert!(!pointer_path(&ws).exists());
        let mut opened = recover(&ws, "without-local", costs).unwrap();
        assert_eq!(opened.binding, *candidate);
        let seen = observe_restored(&opened.store, fixture);
        let (outcomes, status, delivery) = if selector_new {
            (&fixture.outcomes_b, &fixture.status_b, &fixture.delivery_b)
        } else {
            (&fixture.outcomes_a, &fixture.status_a, &fixture.delivery_a)
        };
        assert_eq!(&seen.outcomes, outcomes);
        assert_eq!(&seen.status, status);
        assert_eq!(&seen.delivery, delivery);
        assert_eq!(seen.feed_sha256, fixture.feed_sha256);
        let retry = commit_req(
            "w-multi",
            vec![put("doc/a", "alpha2", 2), put("doc/b", "beta", 2)],
        );
        assert_eq!(opened.store.commit(&retry).unwrap().sequence, 2);
        assert_eq!(opened.store.info().unwrap(), seen.info);
        assert_eq!(feed_digest(&opened.store), seen.feed_sha256);
        assert_eq!(pin.report, fixture.reports[0]);
        drop(pin);
        summary.loss_restores += 1;
        if stop == "before_reply" {
            assert!(selector_new && local_new && !replied);
            summary.synced_before_reply += 1;
            summary.reopened_before_reply += 1;
        }
        if stop == "after_reply" {
            assert!(selector_new && local_new && replied);
            summary.reply_after += 1;
            summary.reopened_after_reply += 1;
        }
        summary.stops += 1;
    }
    summary
}

pub struct ReaderPin {
    _lease: File,
    _manifest: File,
    pub binding: Binding,
    pub report: Report,
}

pub fn pin_reader(root: &Path, binding: &Binding, costs: &mut Costs) -> Result<ReaderPin, Refusal> {
    let lease = lock_file(&super::wire::lease_path(root, binding.generation), false)?;
    costs.locks += 1;
    let package = package_path(root, binding.generation);
    if !package.is_dir() {
        return Err("missing");
    }
    let report = verify_package(&package, costs)?;
    if report.store.store_id != binding.store_id
        || report.store.head != binding.cut.sequence
        || report.sha256 != binding.package_sha256
    {
        return Err("mixed");
    }
    let manifest = File::open(package.join("manifest.json")).map_err(|_| "missing")?;
    Ok(ReaderPin {
        _lease: lease,
        _manifest: manifest,
        binding: binding.clone(),
        report,
    })
}

pub fn retire_package(root: &Path, generation: u64, costs: &mut Costs) -> Result<(), Refusal> {
    costs.retirements += 1;
    let selector = load_binding(&selector_path(root), SELECTOR_SCHEMA)?;
    if selector.generation <= generation {
        return Err("not-replaced");
    }
    select_local(root, costs)?;
    let lease = lock_file(&super::wire::lease_path(root, generation), true)?;
    costs.locks += 1;
    let package = package_path(root, generation);
    if !package.exists() {
        return Err("missing");
    }
    fs::remove_dir_all(&package).map_err(|_| "io")?;
    sync_dir(&root.join("packages"));
    costs.dir_syncs += 1;
    drop(lease);
    Ok(())
}

pub struct PinSummary {
    pub pin_blocks_retirement: usize,
    pub retire_before_replacement: usize,
    pub retire_after_release: usize,
    pub fresh_recovery_without_old: usize,
    pub premature_retirements: usize,
}

pub fn pin_and_retire(root: &Path, fixture: &Fixture, costs: &mut Costs) -> PinSummary {
    let [b0, b1] = &fixture.bindings;
    let ws = scratch(root, "pin-workspace", fixture, [true, true]);
    publish_binding(&ws, b0, costs);
    assert_eq!(retire_package(&ws, 0, costs), Err("not-replaced"));
    assert!(package_path(&ws, 0).is_dir());
    let retire_before_replacement = 1;

    let pin = pin_reader(&ws, b0, costs).unwrap();
    let output = spawn_publish(&ws, b1, None);
    assert!(output.success, "{}", output.stderr);
    let report = output.final_report();
    assert!(!report.busy && report.replied && report.refusal.is_none());
    assert_eq!(output.replies, vec![b1.clone()]);
    costs.add(&report.costs);
    assert_eq!(select_local(&ws, costs).unwrap(), *b1);

    assert_eq!(pin.binding, *b0);
    assert_eq!(pin.report.sha256, b0.package_sha256);
    assert_eq!(retire_package(&ws, 0, costs), Err("busy"));
    assert!(package_path(&ws, 0).is_dir());
    verify_package(&package_path(&ws, 0), costs).unwrap();
    let pin_blocks_retirement = 1;
    drop(pin);

    assert_eq!(retire_package(&ws, 0, costs), Ok(()));
    assert!(!package_path(&ws, 0).exists());
    let retire_after_release = 1;

    let opened = recover(&ws, "fresh", costs).unwrap();
    check_b_state(&opened, fixture);
    let fresh_recovery_without_old = 1;
    PinSummary {
        pin_blocks_retirement,
        retire_before_replacement,
        retire_after_release,
        fresh_recovery_without_old,
        premature_retirements: 0,
    }
}

pub struct LossSummary {
    pub decision_presence: usize,
    pub decision_absence: usize,
    pub retry_checks: usize,
    pub ack_behavior: usize,
    pub no_fallback: usize,
    pub restored_a: usize,
    pub restored_b: usize,
}

fn retry_unchanged(
    store: &mut Store,
    contract: &Fixture,
    outcome: &TransactionOutcome,
    request_id: &str,
) -> usize {
    let before = store.info().unwrap();
    let feed = feed_digest(store);
    let cut = store.pin(None).unwrap();
    let repeated = store.transact(cut, &read_only(request_id)).unwrap();
    assert_eq!(&repeated, outcome);
    assert_eq!(store.info().unwrap(), before);
    assert_eq!(feed_digest(store), feed);
    assert_eq!(store.outcome(request_id).unwrap().as_ref(), Some(outcome));
    assert_eq!(contract.feed_sha256, feed);
    1
}

pub fn loss_and_recovery(root: &Path, fixture: &Fixture, costs: &mut Costs) -> LossSummary {
    assert!(root.join("generated").is_dir());
    fs::remove_dir_all(root.join("generated")).unwrap();
    assert!(!root.join("generated").exists());

    let ws_b = scratch(root, "loss-workspace", fixture, [true, true]);
    init_state(&ws_b, Some(&fixture.bindings[1]), None, costs);
    assert!(!pointer_path(&ws_b).exists());
    let mut opened = recover(&ws_b, "selected", costs).unwrap();
    assert_eq!(opened.binding, fixture.bindings[1]);
    assert_eq!(opened.report, fixture.reports[1]);
    let observed = observe_restored(&opened.store, fixture);
    assert_eq!(observed.info, fixture.info_b);
    assert_eq!(observed.feed_sha256, fixture.feed_sha256);
    assert_eq!(observed.outcomes, fixture.outcomes_b);
    assert_eq!(observed.status, fixture.status_b);
    assert_eq!(observed.delivery, fixture.delivery_b);
    let decision_presence = 3usize;
    assert_eq!(
        subscriber(&opened.store).poll(page(2)).unwrap(),
        fixture.delivery_b
    );
    let before_retry_feed = feed_digest(&opened.store);
    let before_retry_info = opened.store.info().unwrap();
    let mut retry_checks = 0usize;
    retry_checks += retry_unchanged(
        &mut opened.store,
        fixture,
        fixture.outcomes_b[0].as_ref().unwrap(),
        SHARED_DECISION,
    );
    retry_checks += retry_unchanged(
        &mut opened.store,
        fixture,
        fixture.outcomes_b[1].as_ref().unwrap(),
        PRESENT_DECISIONS[0],
    );
    retry_checks += retry_unchanged(
        &mut opened.store,
        fixture,
        fixture.outcomes_b[2].as_ref().unwrap(),
        PRESENT_DECISIONS[1],
    );
    assert_eq!(opened.store.info().unwrap(), before_retry_info);
    assert_eq!(feed_digest(&opened.store), before_retry_feed);
    let token = fixture.delivery_b.token.clone().unwrap();
    let acked = subscriber(&opened.store).ack(&token).unwrap();
    assert_eq!((acked.acknowledged, acked.lag), (3, 0));
    let again = subscriber(&opened.store).ack(&token).unwrap();
    assert_eq!(again, acked);
    assert_eq!(opened.store.info().unwrap(), before_retry_info);
    assert_eq!(feed_digest(&opened.store), before_retry_feed);
    assert_eq!(feed_digest(&opened.store), fixture.feed_sha256);
    let ack_behavior = 1;
    drop(opened);

    let ws_a = scratch(root, "loss-old-workspace", fixture, [true, true]);
    init_state(&ws_a, Some(&fixture.bindings[0]), None, costs);
    let mut opened_a = recover(&ws_a, "old-selected", costs).unwrap();
    assert_eq!(opened_a.binding, fixture.bindings[0]);
    assert_eq!(opened_a.report, fixture.reports[0]);
    let observed_a = observe_restored(&opened_a.store, fixture);
    assert_eq!(observed_a.info, fixture.info_a);
    assert_eq!(observed_a.feed_sha256, fixture.feed_sha256);
    assert_eq!(observed_a.outcomes, fixture.outcomes_a);
    assert_eq!(observed_a.status, fixture.status_a);
    assert_eq!(observed_a.delivery, fixture.delivery_a);
    let decision_absence = 2usize;
    retry_checks += retry_unchanged(
        &mut opened_a.store,
        fixture,
        fixture.outcomes_a[0].as_ref().unwrap(),
        SHARED_DECISION,
    );
    assert_eq!(opened_a.store.outcome(PRESENT_DECISIONS[0]).unwrap(), None);
    assert_eq!(opened_a.store.outcome(PRESENT_DECISIONS[1]).unwrap(), None);
    drop(opened_a);

    let ws_lost = scratch(root, "loss-selected-lost", fixture, [true, true]);
    init_state(&ws_lost, Some(&fixture.bindings[1]), None, costs);
    fs::remove_dir_all(package_path(&ws_lost, 1)).unwrap();
    assert!(package_path(&ws_lost, 0).is_dir());
    assert_eq!(select_local(&ws_lost, costs).err(), Some("missing"));
    let dest = ws_lost.join("recovered-fallback");
    assert_eq!(recover(&ws_lost, "fallback", costs).err(), Some("missing"));
    assert!(!dest.exists());
    let no_fallback = 1;

    LossSummary {
        decision_presence,
        decision_absence,
        retry_checks,
        ack_behavior,
        no_fallback,
        restored_a: 1,
        restored_b: 1,
    }
}

pub fn single_writer_exclusion(root: &Path, fixture: &Fixture, costs: &mut Costs) -> usize {
    let [b0, b1] = &fixture.bindings;
    let ws = scratch(root, "writer-workspace", fixture, [true, true]);
    publish_binding(&ws, b0, costs);
    let selector_before = fs::read(selector_path(&ws)).unwrap();
    let local_before = fs::read(pointer_path(&ws)).unwrap();
    let holder = spawn_holder(&ws);
    assert_eq!(holder.locked.stage, "locked");
    let contender = spawn_publish(&ws, b1, None);
    assert!(contender.success, "{}", contender.stderr);
    let report = contender.final_report();
    assert!(report.busy, "contender not refused");
    assert_eq!(report.refusal.as_deref(), Some("busy"));
    assert!(!report.replied && contender.replies.is_empty());
    costs.add(&report.costs);
    costs.writer_refusals += 1;
    assert_eq!(fs::read(selector_path(&ws)).unwrap(), selector_before);
    assert_eq!(fs::read(pointer_path(&ws)).unwrap(), local_before);
    assert_eq!(select_local(&ws, costs).unwrap(), *b0);
    let released = holder.release();
    costs.add(&released.costs);
    assert_eq!(released.stage, "released");

    let output = spawn_publish(&ws, b1, None);
    assert!(output.success, "{}", output.stderr);
    let report = output.final_report();
    assert!(!report.busy && report.replied && report.refusal.is_none());
    assert_eq!(output.replies, vec![b1.clone()]);
    costs.add(&report.costs);
    assert_eq!(select_local(&ws, costs).unwrap(), *b1);
    let stale = spawn_publish(&ws, b0, None);
    assert!(stale.success && stale.replies.is_empty());
    assert_eq!(
        stale.final_report().refusal.as_deref(),
        Some("wrong-successor")
    );
    costs.add(&stale.final_report().costs);
    assert_eq!(select_local(&ws, costs).unwrap(), *b1);
    1
}

pub fn equal_head_control(fixture: &Fixture) -> (usize, usize) {
    let accepted: usize = fixture
        .reports
        .iter()
        .filter(|report| {
            report.store.store_id == fixture.bindings[0].store_id
                && report.store.head == fixture.bindings[0].cut.sequence
                && report.store.events == fixture.info_a.events
        })
        .count();
    let selected: usize = fixture
        .bindings
        .iter()
        .filter(|candidate| select_binding(&fixture.bindings[1], candidate).is_ok())
        .count();
    (accepted, selected)
}
