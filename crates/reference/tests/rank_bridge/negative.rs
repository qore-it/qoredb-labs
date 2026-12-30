use qoredb::{Cut, SearchSelector, Selector, Transaction, VersionId};
use qoredb_goals::canonical::sha256_hex;
use std::fs;
use std::path::Path;

use super::fixture::copy_tree;
use super::format::Refusal;
use super::inventory::PartPin;
use super::part::Part;
use super::query::{Composite, QueryOptions};

pub struct NegativeInputs<'a> {
    pub root: &'a Path,
    pub prefix_pin: &'a PartPin,
    pub suffix_pin: &'a PartPin,
    pub bridge: &'a Composite,
    pub store_id: &'a str,
    pub initial_txs: &'a [Transaction],
    pub cut65: Cut,
}

pub struct NegativeStats {
    pub gap_refused: bool,
    pub suffix_only_posting_gap_refused: bool,
    pub tombstone_chain_gap_refused: bool,
    pub damaged_posting_gap_refused: bool,
    pub manifest_tamper_refused: bool,
    pub non_genesis_prefix_refused: bool,
    pub wrong_boundary_refused: bool,
}

pub fn verify(inputs: NegativeInputs<'_>) -> NegativeStats {
    let latest = SearchSelector::One(Selector::Latest);

    let gap = copy_pair(inputs.root, "gap", inputs.prefix_pin, inputs.suffix_pin);
    let one = inputs
        .bridge
        .query(inputs.cut65, "one", &options(latest))
        .unwrap();
    let doc_id: VersionId = one
        .items
        .iter()
        .find(|hit| hit.version.entity == "m/keep")
        .unwrap()
        .version
        .id;
    fs::remove_file(
        gap.0
            .root
            .join("docs")
            .join(format!("{}_{}.json", doc_id.transaction, doc_id.ordinal)),
    )
    .unwrap();
    let gap_bridge = Composite::open(&gap.0, &gap.1).unwrap();
    let gap_refused = matches!(
        gap_bridge.query(inputs.cut65, "one", &options(latest)),
        Err(Refusal::Gap(_))
    );

    let missing_posting = copy_pair(
        inputs.root,
        "suffix-only",
        inputs.prefix_pin,
        inputs.suffix_pin,
    );
    fs::remove_file(
        missing_posting
            .1
            .root
            .join("postings")
            .join(format!("{}.json", sha256_hex(b"zephyr"))),
    )
    .unwrap();
    let missing_posting_bridge = Composite::open(&missing_posting.0, &missing_posting.1).unwrap();
    let suffix_only_posting_gap_refused = matches!(
        missing_posting_bridge.query(inputs.cut65, "zephyr", &options(latest)),
        Err(Refusal::Gap(_))
    );

    let missing_chain = copy_pair(
        inputs.root,
        "tombstone",
        inputs.prefix_pin,
        inputs.suffix_pin,
    );
    fs::remove_file(
        missing_chain
            .1
            .root
            .join("entities")
            .join(format!("{}.json", sha256_hex(b"tomb/hit"))),
    )
    .unwrap();
    let missing_chain_bridge = Composite::open(&missing_chain.0, &missing_chain.1).unwrap();
    let cut4 = Cut {
        store_id: inputs.cut65.store_id,
        sequence: 4,
    };
    let tombstone_chain_gap_refused = matches!(
        missing_chain_bridge.query(cut4, "red", &options(latest)),
        Err(Refusal::Gap(_))
    );

    let damaged = copy_pair(inputs.root, "damaged", inputs.prefix_pin, inputs.suffix_pin);
    let damaged_path = damaged
        .1
        .root
        .join("postings")
        .join(format!("{}.json", sha256_hex(b"red")));
    let mut bytes = fs::read(&damaged_path).unwrap();
    bytes[0] ^= 1;
    fs::write(&damaged_path, &bytes).unwrap();
    let damaged_bridge = Composite::open(&damaged.0, &damaged.1).unwrap();
    let damaged_posting_gap_refused = matches!(
        damaged_bridge.query(inputs.cut65, "red", &options(latest)),
        Err(Refusal::Gap(_))
    );

    let tampered = copy_pair(
        inputs.root,
        "tampered",
        inputs.prefix_pin,
        inputs.suffix_pin,
    );
    let mut manifest = fs::read(&tampered.0.manifest).unwrap();
    manifest.push(b' ');
    fs::write(&tampered.0.manifest, &manifest).unwrap();
    let manifest_tamper_refused = matches!(
        Composite::open(&tampered.0, &tampered.1),
        Err(Refusal::Gap(_))
    );

    let non_genesis_root = inputs.root.join("neg/non-genesis/prefix");
    let non_genesis_manifest = inputs.root.join("neg/manifests/non-genesis-prefix.json");
    let (_, _, non_genesis_pin) = Part::build(
        &non_genesis_root,
        &non_genesis_manifest,
        inputs.store_id,
        2,
        &inputs.initial_txs[1..3],
        None,
    )
    .unwrap();
    let non_genesis_prefix_refused = matches!(
        Composite::open(&non_genesis_pin, inputs.suffix_pin),
        Err(Refusal::NonGenesisPrefix { start: 2 })
    );

    let wrong_root = inputs.root.join("neg/wrong-boundary/suffix");
    let wrong_manifest = inputs.root.join("neg/manifests/wrong-boundary-suffix.json");
    let (_, _, wrong_pin) = Part::build(
        &wrong_root,
        &wrong_manifest,
        inputs.store_id,
        5,
        &inputs.initial_txs[4..],
        Some(inputs.bridge.prefix()),
    )
    .unwrap();
    let wrong_boundary_refused = matches!(
        Composite::open(inputs.prefix_pin, &wrong_pin),
        Err(Refusal::WrongBoundary { .. })
    );

    assert!(gap_refused);
    assert!(suffix_only_posting_gap_refused);
    assert!(tombstone_chain_gap_refused);
    assert!(damaged_posting_gap_refused);
    assert!(manifest_tamper_refused);
    assert!(non_genesis_prefix_refused);
    assert!(wrong_boundary_refused);
    NegativeStats {
        gap_refused,
        suffix_only_posting_gap_refused,
        tombstone_chain_gap_refused,
        damaged_posting_gap_refused,
        manifest_tamper_refused,
        non_genesis_prefix_refused,
        wrong_boundary_refused,
    }
}

fn options(selector: SearchSelector) -> QueryOptions {
    QueryOptions {
        selector,
        rows: 256,
        examined: 1_000_000,
        after: None,
    }
}

fn copy_pair(root: &Path, name: &str, prefix: &PartPin, suffix: &PartPin) -> (PartPin, PartPin) {
    let base = root.join("neg").join(name);
    let prefix_root = base.join("prefix");
    let prefix_manifest = base.join("manifests/prefix.json");
    let suffix_root = base.join("suffix");
    let suffix_manifest = base.join("manifests/suffix.json");
    copy_tree(&prefix.root, &prefix_root);
    copy_tree(&suffix.root, &suffix_root);
    copy_manifest(&prefix.manifest, &prefix_manifest);
    copy_manifest(&suffix.manifest, &suffix_manifest);
    (
        prefix.with_paths(&prefix_root, &prefix_manifest),
        suffix.with_paths(&suffix_root, &suffix_manifest),
    )
}

fn copy_manifest(source: &Path, target: &Path) {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::copy(source, target).unwrap();
}
