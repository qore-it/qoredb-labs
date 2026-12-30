use super::*;
use serde_json::Value;
use std::{fs, path::PathBuf};

fn labs() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn invoke(root: &Path, args: &[&str]) -> Result<(u8, Value)> {
    let (rc, raw) = run(
        root,
        args.iter()
            .copied()
            .chain(["--json"])
            .map(str::to_string)
            .collect(),
    )?;
    Ok((rc, serde_json::from_str(&raw).unwrap()))
}

#[test]
fn public_census_and_overlapping_numbers() {
    let root = labs();
    let (rc, info) = invoke(&root, &["--check"]).unwrap();
    assert_eq!(rc, 0);
    assert!(info["findings"].as_u64().unwrap() >= 148);
    assert!(info["design_notes"].as_u64().unwrap() >= 50);
    assert_eq!(info["tracks"].as_array().unwrap().len(), 7);
    let (_, hits) = invoke(&root, &["D018"]).unwrap();
    for id in ["repair-018", "arch-d018"] {
        assert!(
            hits["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["id"] == id)
        );
    }
    let c = catalog::load(&root).unwrap();
    for n in 1..=77 {
        let alias = format!("arch-d{n:03}");
        let owners = c.cards.values().filter(|r| named(r, &alias)).count();
        assert_eq!(owners, 1, "{alias}");
    }
    let (_, r) = invoke(&root, &["--id", "ARCH-D077"]).unwrap();
    let d = &r["results"][0];
    assert_eq!(d["id"], "protection-077");
    assert!(
        d["architecture"]
            .as_str()
            .unwrap()
            .starts_with("docs/architecture.md:")
    );
    let source: Value = serde_json::from_str(
        &fs::read_to_string(root.join("docs/research/protection-077.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(source["reopen_if"], d["reopen_if"]);
    assert_eq!(source["finding"], d["finding"]);
    assert_eq!(source["change"]["strongest_control"], d["control"]);
}

#[test]
fn query_is_cross_track_and_not_a_novelty_certificate() {
    let root = labs();
    let (status, hits) = invoke(&root, &["--review", "folio"]).unwrap();
    assert_eq!(status, 3);
    assert_eq!(hits["stop"], true);
    assert!(
        hits["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "folio" && r["finding"].as_str().unwrap().contains("111.97"))
    );
    let (rc, other) = invoke(&root, &["--review", "unrecorded-test-family"]).unwrap();
    assert_eq!(rc, 0);
    assert!(
        other["message"]
            .as_str()
            .unwrap()
            .contains("not evidence of novelty")
    );
    assert!(invoke(&root, &["--review", "folio", "--track", "R5"]).is_err());
    for key in [
        "whole-run-compaction",
        "misses-retry",
        "coupled-protected-service",
    ] {
        assert_eq!(invoke(&root, &["--review", key]).unwrap().0, 3);
    }
}

#[test]
fn filters_intersect_and_expose_truncation() {
    let root = labs();
    let (_, p) = invoke(
        &root,
        &[
            "--track", "r5", "--goal", "g07", "--status", "pivot", "--limit", "1",
        ],
    )
    .unwrap();
    assert_eq!(p["returned"], 1);
    assert!(p["total"].as_u64().unwrap() > 1);
    let r = &p["results"][0];
    assert_eq!(r["disposition"], "pivot");
    assert!(r["tracks"].as_array().unwrap().contains(&json!("R5")));
    assert!(r["goals"].as_array().unwrap().contains(&json!("G07")));
    let (_, p) = invoke(&root, &["Idempotency", "MISSES"]).unwrap();
    assert!(
        p["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["id"] == "folio")
    );
    let (_, p) = invoke(&root, &["--review", "projection-proof-lifecycle"]).unwrap();
    for id in ["lifecycle-070", "lifecycle-logical-070"] {
        assert!(
            p["results"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["id"] == id)
        );
    }
}

#[test]
fn reject_unknown_or_conflicting_filters() {
    for args in [
        vec!["--track", "R08"],
        vec!["--goal", "G10"],
        vec!["--status", "approved"],
        vec!["--limit", "0"],
        vec!["--docs"],
        vec!["--review", ""],
        vec!["--all", "--limit", "2"],
        vec!["--check", "something"],
        vec!["--unknown"],
        vec!["--track", "R1", "--track", "R2"],
        vec!["--docs", "--goal", "G03", "retry"],
    ] {
        assert!(invoke(&labs(), &args).is_err(), "{args:?}");
    }
}

fn put(root: &Path, name: &str, content: impl AsRef<[u8]>) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

// Exercise future proposals in a disposable checkout. Never change
// the real findings or make tomorrow's plans part of today's fixture.
fn sandbox() -> tempfile::TempDir {
    let src = labs();
    let tmp = tempfile::tempdir().unwrap();
    let copy = |path: &str| put(tmp.path(), path, fs::read(src.join(path)).unwrap());
    for path in ["docs/architecture.md", catalog::TRACKS, "README.md"] {
        copy(path);
    }
    for f in ["architecture", "early", "recent", "foundations", "designs"] {
        copy(&format!("docs/findings/{f}.json"));
    }
    for c in catalog::load(&src)
        .unwrap()
        .cards
        .values()
        .filter(|r| r.historical)
    {
        if !c.source.contains('#') {
            copy(&c.source);
        }
    }
    verify_log(tmp.path(), "");
    tmp
}

fn verify_log(dir: &Path, line: &str) {
    put(
        dir,
        "docs/verification.md",
        format!("# Verification\n\n{line}\n{}\n", lineage::BOUNDARY),
    );
}

fn proposal(dir: &Path, id: &str) -> Value {
    let plan = format!("docs/research/{id}-protocol.md");
    put(
        dir,
        &plan,
        format!("Scoped {id} test of separately verified page decisions."),
    );
    json!({"id":id,"title":format!("{id} lookup under page replacement"),
        "tracks":["R2","R6"],"goals":["G03","G08"],
        "family":"whole-run-receipt-compaction","terms":["split receipt pages"],
        "disposition":"planned","plan":plan,"prior":["folio"],
        "control":"Paid whole-run compaction with identical readback",
        "changed_context":format!("{id} replaces the indivisible daily cohort with bounded independent pages.")})
}

fn save(dir: &Path, v: &Value) {
    let path = format!("docs/findings/{}.json", v["id"].as_str().unwrap());
    put(dir, &path, v.to_string());
}

fn bad(dir: &Path, why: &str) {
    let err = invoke(dir, &["--check"]).unwrap_err();
    assert!(err.contains(why), "expected {why}, got {err}");
}

#[test]
fn a_plan_blocks_other_tracks_and_closes_in_place() {
    let tmp = sandbox();
    let dir = tmp.path();
    let mut p = proposal(dir, "new-route");
    save(dir, &p);
    let (_, o) = invoke(dir, &[]).unwrap();
    assert_eq!(o["plans"][0]["id"], "new-route");
    let (rc, r) = invoke(dir, &["--review", "folio"]).unwrap();
    assert_eq!(rc, 3);
    assert_eq!(r["heads"], json!(["new-route"]));
    let mut other = proposal(dir, "second");
    other["tracks"] = json!(["R1"]);
    save(dir, &other);
    bad(dir, "competing");
    other["prior"] = json!(["new-route"]);
    save(dir, &other);
    bad(dir, "unfinished plan");
    fs::remove_file(dir.join("docs/findings/second.json")).unwrap();

    p["disposition"] = json!("pivot");
    p["finding"] = json!("Changed pages still left unseen membership.");
    p["reopen_if"] = json!("Independent coverage survives a split.");
    p["source"] = json!("docs/research/new-route.md");
    put(
        dir,
        "docs/research/new-route.md",
        "A first result with published boundary cases.",
    );
    save(dir, &p);
    bad(dir, "missing Findings:");
    verify_log(dir, "## Receipt page result\n\nFindings: new-route");
    let (_, o) = invoke(dir, &[]).unwrap();
    assert_eq!(o["plans"], json!([]));
    other["prior"] = json!(["folio"]);
    save(dir, &other);
    bad(dir, "stale");
    other["prior"] = json!(["new-route"]);
    save(dir, &other);
    let (_, r) = invoke(dir, &["--review", "new-route"]).unwrap();
    assert_eq!(r["heads"], json!(["second"]));
    assert_eq!(r["total"], 3);
    assert_eq!(r["results"][0]["disposition"], "planned");
}

#[test]
fn context_cannot_be_blank_or_reuse_the_previous_conclusion() {
    let tmp = sandbox();
    let dir = tmp.path();
    let mut p = proposal(dir, "revisit");
    let old = catalog::load(dir).unwrap();
    for value in ["", "try again", &old.cards["folio"].reopen_if] {
        p["changed_context"] = json!(value);
        save(dir, &p);
        bad(dir, "change");
    }
    p = proposal(dir, "revisit");
    p["prior"] = json!([]);
    save(dir, &p);
    bad(dir, "current family head");
    p["prior"] = json!(["nonexistent-prior"]);
    save(dir, &p);
    bad(dir, "unknown prior");
    p["prior"] = json!([]);
    p["family"] = json!("retry-misses");
    save(dir, &p);
    bad(dir, "already names");
    p["family"] = json!("distinct-approach");
    p["accidental_field"] = json!("oops");
    save(dir, &p);
    bad(dir, "unknown field");
}

#[test]
fn no_partial_catalog_or_untracked_verification() {
    let tmp = sandbox();
    let dir = tmp.path();
    verify_log(dir, "## New test\n\nNo record");
    bad(dir, "needs one Findings:");
    verify_log(dir, "## New test\n\nFindings: missing-test");
    bad(dir, "unknown or unfinished");
    verify_log(
        dir,
        "## Release bookkeeping\n\nInfrastructure: no architectural result",
    );
    assert!(invoke(dir, &["--check"]).is_ok());
    fs::remove_file(dir.join("docs/findings/recent.json")).unwrap();
    bad(dir, "legacy inventory");
}

#[test]
fn full_text_is_live_and_public_only() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    put(dir, "README.md", "# Project");
    let name = "docs/research/report.md";
    put(
        dir,
        name,
        "# Early\n\n## Unusual Coverage\n\nThis source has a unique counterexample.",
    );
    for q in ["Unusual Coverage", "unique counterexample"] {
        let (_, r) = invoke(dir, &["--docs", q]).unwrap();
        assert_eq!(r["results"][0]["source"], name);
    }
    put(dir, name, "# Changed\n\nAn entirely different finding.");
    assert_eq!(
        invoke(dir, &["--docs", "counterexample"]).unwrap().1["total"],
        0
    );
    assert!(catalog::public_file(dir, "docs/../README.md").is_err());
    std::os::unix::fs::symlink(dir.join("README.md"), dir.join("docs/alias.md")).unwrap();
    assert!(invoke(dir, &["--docs", "Project"]).is_err());
}

#[test]
fn public_design_note_cannot_relabel_an_old_observation() {
    let tmp = sandbox();
    let dir = tmp.path();
    let mut next = proposal(dir, "new-public-note");
    next["disposition"] = json!("pivot");
    next["source"] = json!("docs/research/new-public-note.json");
    save(dir, &next);
    verify_log(dir, "## New public result\n\nFindings: new-public-note");
    let old = fs::read(dir.join("docs/research/repair-018.json")).unwrap();
    let mut note: Value = serde_json::from_slice(&old).unwrap();
    let path = next["source"].as_str().unwrap();
    note["hypothesis"] = next["title"].clone();
    note["change"]["strongest_control"] = next["control"].clone();
    note["finding"] = json!("Page size alone did not pay for restore.");
    note["reopen_if"] = json!("The selected generation survives donor loss.");
    put(dir, path, note.to_string());
    bad(dir, "must match card, plan and control");
    let plan = dir.join(next["plan"].as_str().unwrap());
    note["change"]["plan_sha256"] = json!(qoredb_goals::canonical::sha256_hex(
        &fs::read(&plan).unwrap()
    ));
    put(dir, path, note.to_string());
    bad(dir, "repeated design evidence");
    note["evidence_sha256"] = json!(qoredb_goals::canonical::sha256_hex(
        b"distinct test evidence"
    ));
    put(dir, path, note.to_string());
    let (_, r) = invoke(dir, &["--id", "new-public-note"]).unwrap();
    assert_eq!(r["results"][0]["finding"], note["finding"]);
    assert_eq!(r["results"][0]["reopen_if"], note["reopen_if"]);
    fs::write(plan, "changed inputs").unwrap();
    bad(dir, "must match card, plan and control");
}

#[test]
fn copied_documents_and_circular_lineage_are_not_new_evidence() {
    let tmp = sandbox();
    let dir = tmp.path();
    let mut a = proposal(dir, "scope-a");
    let mut b = proposal(dir, "scope-b");
    b["family"] = json!("independent-claim");
    for (p, id, prior) in [
        (&mut a, "scope-a", json!(["folio", "scope-b"])),
        (&mut b, "scope-b", json!(["scope-a"])),
    ] {
        p["source"] = json!(format!("docs/research/{id}.md"));
        p["disposition"] = json!("blocked");
        p["prior"] = prior;
        p["finding"] = json!(format!("{id} lacks a matched device."));
        p["reopen_if"] = json!("A covered device becomes available.");
        put(
            dir,
            p["source"].as_str().unwrap(),
            format!("Test observation {id}"),
        );
        save(dir, p);
    }
    verify_log(dir, "## Results\n\nFindings: scope-a, scope-b");
    bad(dir, "cycle");
    a["prior"] = json!(["folio"]);
    save(dir, &a);
    assert!(invoke(dir, &["--check"]).is_ok());
    put(
        dir,
        b["source"].as_str().unwrap(),
        "Test  observation\nscope-a",
    );
    bad(dir, "same document");
}
