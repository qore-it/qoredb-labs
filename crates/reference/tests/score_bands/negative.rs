use qoredb::{Cut, SearchSelector, Selector, Store};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

use super::fixture::copy_tree;
use super::format::*;
use super::model::Model;
use super::query::QueryOptions;
use super::storage::{
    entity_path, keys_path, manifest_path, meta_path, snapshot_path, totals_path, tx_path,
};

#[derive(Clone, Debug, Default, Serialize)]
pub struct NegativeStats {
    pub coverage_refused: bool,
    pub missing_totals_refused: bool,
    pub missing_keys_refused: bool,
    pub keys_omitted_refused: bool,
    pub missing_group_snapshot_refused: bool,
    pub missing_transaction_refused: bool,
    pub missing_meta_refused: bool,
    pub missing_manifest_refused: bool,
    pub pin_mismatch_refused: bool,
    pub manifest_tamper_refused: bool,
    pub changed_metadata_refused: bool,
    pub cold_group_digest_refused: bool,
    pub cold_missing_group_refused: bool,
    pub middle_snapshot_refused: bool,
    pub newest_snapshot_refused: bool,
    pub suppressed_group_refused: bool,
    pub wrong_scope_refused: bool,
    pub truncated_header_refused: bool,
    pub changed_totals_refused: bool,
    pub missing_policy_state_refused: bool,
    pub changed_policy_state_refused: bool,
    pub unknown_policy_entity_refused: bool,
    pub unsupported_selector_refused: bool,
    pub tampered_cursor_refused: bool,
    pub wrong_query_cursor_refused: bool,
    pub wrong_cut_cursor_refused: bool,
    pub wrong_policy_cursor_refused: bool,
}

pub struct NegativeInputs<'a> {
    pub root: &'a Path,
    pub model_root: &'a Path,
    pub manifest_pin: &'a str,
    pub cut65: Cut,
    pub full: &'a Store,
}

fn options(selector: SearchSelector, rows: usize) -> QueryOptions {
    QueryOptions {
        selector,
        rows,
        examined: 100_000,
        after: None,
        policy: Policy::open(),
    }
}

fn deny_options(entity: &str) -> QueryOptions {
    QueryOptions {
        policy: Policy::deny("deny-negative", entity),
        ..options(SearchSelector::One(Selector::Latest), 20)
    }
}

fn copy_model(inputs: &NegativeInputs<'_>, name: &str) -> PathBuf {
    let dest = inputs.root.join("negative").join(name);
    copy_tree(inputs.model_root, &dest);
    dest
}

fn gap<T>(result: Result<T>) -> bool {
    matches!(result, Err(Refusal::Gap(_)))
}

fn red_latest() -> GroupKey {
    GroupKey {
        view: ViewKind::Latest,
        term: "red".into(),
        frequency: 1,
        length: 1,
    }
}

fn empty_alpha() -> GroupKey {
    GroupKey {
        view: ViewKind::Latest,
        term: "alpha".into(),
        frequency: 1,
        length: 2,
    }
}

pub fn verify(inputs: NegativeInputs<'_>) -> NegativeStats {
    let latest = SearchSelector::One(Selector::Latest);
    let pin = inputs.manifest_pin;
    let model = Model::open(inputs.model_root, pin).unwrap().0;
    let mut out = NegativeStats::default();

    let future = Cut {
        store_id: inputs.cut65.store_id,
        sequence: 66,
    };
    out.coverage_refused = matches!(
        model.query(future, "red", &options(latest, 20)),
        Err(Refusal::Coverage {
            requested: 66,
            covered: 65
        })
    );

    let path = copy_model(&inputs, "missing-totals");
    fs::remove_file(totals_path(&path, 65)).unwrap();
    let copy = Model::open(&path, pin).unwrap().0;
    out.missing_totals_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "missing-keys");
    fs::remove_file(keys_path(&path, "zephyr")).unwrap();
    let copy = Model::open(&path, pin).unwrap().0;
    out.missing_keys_refused = gap(copy.query(inputs.cut65, "zephyr", &options(latest, 20)));

    let path = copy_model(&inputs, "omitted-keys");
    let keys = fs::read_to_string(keys_path(&path, "red")).unwrap();
    let trimmed = keys.lines().collect::<Vec<_>>();
    let mut rewritten = trimmed[..trimmed.len() - 1].join("\n");
    rewritten.push('\n');
    fs::write(keys_path(&path, "red"), rewritten).unwrap();
    let copy = Model::open(&path, pin).unwrap().0;
    out.keys_omitted_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "missing-newest-group");
    let copy = Model::open(&path, pin).unwrap().0;
    fs::remove_file(snapshot_path(
        &path,
        &GroupKey {
            view: ViewKind::Latest,
            term: "zephyr".into(),
            frequency: 1,
            length: 1,
        },
        5,
    ))
    .unwrap();
    out.missing_group_snapshot_refused =
        gap(copy.query(inputs.cut65, "zephyr", &options(latest, 20)));

    let path = copy_model(&inputs, "missing-tx");
    fs::remove_file(tx_path(&path, 1)).unwrap();
    let copy = Model::open(&path, pin).unwrap().0;
    out.missing_transaction_refused =
        gap(copy.query(inputs.cut65, "alpha beta", &options(latest, 20)));

    let path = copy_model(&inputs, "missing-meta");
    fs::remove_file(meta_path(&path)).unwrap();
    out.missing_meta_refused = gap(Model::open(&path, pin));

    let path = copy_model(&inputs, "missing-manifest");
    fs::remove_file(manifest_path(&path)).unwrap();
    out.missing_manifest_refused = gap(Model::open(&path, pin));

    out.pin_mismatch_refused = gap(Model::open(
        inputs.model_root,
        "0000000000000000000000000000000000000000000000000000000000000000",
    ));

    let path = copy_model(&inputs, "tampered-manifest");
    let raw = fs::read(manifest_path(&path)).unwrap();
    let mut tampered = raw.clone();
    tampered.push(b' ');
    fs::write(manifest_path(&path), tampered).unwrap();
    out.manifest_tamper_refused = gap(Model::open(&path, pin));

    let path = copy_model(&inputs, "changed-meta");
    let raw = fs::read(meta_path(&path)).unwrap();
    let mut changed = raw.clone();
    changed.push(b' ');
    fs::write(meta_path(&path), changed).unwrap();
    out.changed_metadata_refused = gap(Model::open(&path, pin));

    let path = copy_model(&inputs, "cold-changed-group");
    let red42 = snapshot_path(&path, &red_latest(), 42);
    let mut raw = fs::read(&red42).unwrap();
    raw.push(b'\n');
    fs::write(&red42, raw).unwrap();
    out.cold_group_digest_refused = gap(Model::open(&path, pin));

    let path = copy_model(&inputs, "cold-missing-group");
    fs::remove_file(snapshot_path(
        &path,
        &GroupKey {
            view: ViewKind::Latest,
            term: "zephyr".into(),
            frequency: 1,
            length: 1,
        },
        1,
    ))
    .unwrap();
    out.cold_missing_group_refused = gap(Model::open(&path, pin));

    let path = copy_model(&inputs, "middle-snapshot");
    let copy = Model::open(&path, pin).unwrap().0;
    fs::remove_file(snapshot_path(&path, &red_latest(), 4)).unwrap();
    let cut4 = inputs.full.pin(Some(4)).unwrap();
    out.middle_snapshot_refused = gap(copy.query(cut4, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "newest-snapshot");
    let copy = Model::open(&path, pin).unwrap().0;
    fs::remove_file(snapshot_path(&path, &red_latest(), 42)).unwrap();
    out.newest_snapshot_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "suppressed-group");
    let copy = Model::open(&path, pin).unwrap().0;
    fs::remove_file(snapshot_path(&path, &empty_alpha(), 4)).unwrap();
    out.suppressed_group_refused = gap(copy.query(inputs.cut65, "alpha", &options(latest, 20)));

    let path = copy_model(&inputs, "wrong-scope");
    let copy = Model::open(&path, pin).unwrap().0;
    let red42 = snapshot_path(&path, &red_latest(), 42);
    let raw = fs::read_to_string(&red42).unwrap();
    let rewritten = raw.replacen("latest", "all", 1);
    fs::write(&red42, rewritten).unwrap();
    out.wrong_scope_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "truncated-header");
    let copy = Model::open(&path, pin).unwrap().0;
    let red42 = snapshot_path(&path, &red_latest(), 42);
    fs::write(&red42, b"{\"view\":").unwrap();
    out.truncated_header_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "changed-totals");
    let copy = Model::open(&path, pin).unwrap().0;
    let totals = totals_path(&path, 65);
    let mut raw = fs::read(&totals).unwrap();
    raw.push(b' ');
    fs::write(&totals, raw).unwrap();
    out.changed_totals_refused = gap(copy.query(inputs.cut65, "red", &options(latest, 20)));

    let path = copy_model(&inputs, "missing-policy");
    let copy = Model::open(&path, pin).unwrap().0;
    fs::remove_file(entity_path(&path, "bulk/010")).unwrap();
    out.missing_policy_state_refused =
        gap(copy.query(inputs.cut65, "red", &deny_options("bulk/010")));

    let path = copy_model(&inputs, "changed-policy");
    let copy = Model::open(&path, pin).unwrap().0;
    let entity = entity_path(&path, "bulk/010");
    let mut raw = fs::read(&entity).unwrap();
    raw.push(b' ');
    fs::write(&entity, raw).unwrap();
    out.changed_policy_state_refused =
        gap(copy.query(inputs.cut65, "red", &deny_options("bulk/010")));

    out.unknown_policy_entity_refused =
        gap(model.query(inputs.cut65, "red", &deny_options("never/published")));

    out.unsupported_selector_refused = matches!(
        model.query(
            inputs.cut65,
            "red",
            &options(SearchSelector::One(Selector::Oldest), 20),
        ),
        Err(Refusal::Unsupported(_))
    );

    let token = model
        .query(inputs.cut65, "red", &options(latest, 2))
        .unwrap()
        .next
        .expect("next token");
    let mut tampered = token.clone();
    let last = tampered.pop().unwrap();
    tampered.push(if last == 'a' { 'b' } else { 'a' });
    out.tampered_cursor_refused = matches!(
        model.query(
            inputs.cut65,
            "red",
            &QueryOptions {
                after: Some(tampered),
                ..options(latest, 2)
            },
        ),
        Err(Refusal::InvalidCursor)
    );
    out.wrong_query_cursor_refused = matches!(
        model.query(
            inputs.cut65,
            "adv",
            &QueryOptions {
                after: Some(token.clone()),
                ..options(latest, 2)
            },
        ),
        Err(Refusal::InvalidCursor)
    );
    let cut64 = inputs.full.pin(Some(64)).unwrap();
    out.wrong_cut_cursor_refused = matches!(
        model.query(
            cut64,
            "red",
            &QueryOptions {
                after: Some(token.clone()),
                ..options(latest, 2)
            },
        ),
        Err(Refusal::InvalidCursor)
    );
    out.wrong_policy_cursor_refused = matches!(
        model.query(
            inputs.cut65,
            "red",
            &QueryOptions {
                after: Some(token),
                policy: Policy::deny("deny-one", "bulk/010"),
                ..options(latest, 2)
            },
        ),
        Err(Refusal::InvalidCursor)
    );
    out
}
