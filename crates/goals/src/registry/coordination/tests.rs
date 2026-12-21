use super::*;
use crate::registry::coordination::surfaces::{LABS_FILES, PRODUCTION_FILES, summarize};
use std::os::unix::fs::symlink;
use tempfile::{TempDir, tempdir};

struct Pair {
    _base: TempDir,
    labs: PathBuf,
    owner: PathBuf,
    source: String,
}

fn write(path: &Path, data: &impl Serialize) {
    fs::write(path, serde_json::to_vec_pretty(data).unwrap()).unwrap();
}

fn proposal(c: char) -> Proposal {
    Proposal {
        name: format!("source-{c}"),
        source: Source {
            revision: c.to_string().repeat(40),
            version: "0.1.0".into(),
            files: 20,
            manifest_sha256: "1".repeat(64),
            tree_sha256: "2".repeat(64),
            lock_sha256: "3".repeat(64),
            verification_sha256: "4".repeat(64),
        },
    }
}

fn change(path: &Path, update: impl FnOnce(&mut Value)) {
    let mut v = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    update(&mut v);
    write(path, &v);
}

impl Pair {
    fn new() -> Self {
        let temp = tempdir().unwrap();
        let labs = temp.path().join("labs");
        let owner = temp.path().join("owner");
        for (root, paths) in [(&labs, LABS_FILES), (&owner, PRODUCTION_FILES)] {
            for file in paths {
                let p = root.join(file);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(p, b"fixture").unwrap();
            }
        }
        fs::create_dir(owner.join("history")).unwrap();
        let pin = register(&labs.join("registry"), EMPTY, proposal('a')).unwrap();
        write(
            &owner.join("source.json"),
            &json!({"project":LABS,"revision":"a".repeat(40),"candidate":"source-a","source_sha256":pin}),
        );
        fs::write(
            owner.join("requirements/single-node.json"),
            crate::release::DEFAULT,
        )
        .unwrap();
        write(
            &owner.join("qualification/verifier.json"),
            &json!({"schema":"qoredb/verifier/v1","revision":"c".repeat(40)}),
        );
        write(
            &owner.join("releases/candidate.json"),
            &json!({"schema":"qoredb/candidate/v1","release":"0.1.0-rc.1",
            "source_sha256":pin,"plan_sha256":sha256_hex(crate::release::DEFAULT),"performance_sha256":sha256_hex(b"fixture")}),
        );
        for (root, id, other, accepted) in [
            (
                &labs,
                LABS,
                OWNER,
                summarize(&owner, PRODUCTION_FILES).unwrap().sha256,
            ),
            (
                &owner,
                OWNER,
                LABS,
                summarize(&labs, LABS_FILES).unwrap().sha256,
            ),
        ] {
            write(
                &root.join("coordination.json"),
                &json!({"schema":"qoredb/coordination/v1","project":id,
                "peer":other,"accepted_peer_sha256":accepted,"source_head":pin,"history_heads":{},
                "notices":[],"acknowledged":[],"resolved":[]}),
            );
        }
        Self {
            _base: temp,
            labs,
            owner,
            source: pin,
        }
    }
    fn view(&self) -> Value {
        status(&self.labs, &self.owner).unwrap()
    }
    fn event(&self, tag: &str, action: Action, head: &str) -> String {
        record(
            &self.labs.join("registry"),
            &self.owner.join("history/test"),
            head,
            Event {
                schema: "qoredb/production-event/v1".into(),
                installation: "test".into(),
                release: "rc".into(),
                source_sha256: self.source.clone(),
                at_unix_seconds: 1,
                evidence_sha256: sha256_hex(tag.as_bytes()),
                action,
            },
        )
        .unwrap()
    }
}

#[test]
fn both_projects_detect_changes_without_rewriting_or_approving() {
    let pair = Pair::new();
    let view = pair.view();
    assert_eq!(view["ready"], true);
    assert_eq!(view["production_approved"], false);
    assert_eq!(view["deployment_authorized"], false);
    assert_eq!(view["candidate"]["limits_configured"], false);
    assert!(view["surfaces"][LABS]["sha256"].is_string());
    let control = pair.owner.join("coordination.json");
    let bytes = fs::read(&control).unwrap();
    fs::write(pair.labs.join("docs/contract.md"), b"breaking change").unwrap();
    let view = pair.view();
    assert_eq!(view["ready"], false);
    assert_eq!(view["blockers"].as_array().unwrap().len(), 1);
    assert_eq!(fs::read(&control).unwrap(), bytes);
    change(&control, |v| {
        v["accepted_peer_sha256"] = view["surfaces"][LABS]["sha256"].clone()
    });
    assert_eq!(pair.view()["ready"], true);
    fs::write(pair.owner.join("src/release.rs"), b"changed").unwrap();
    let pending = pair.view();
    assert_eq!(pending["ready"], false);
    assert_eq!(pending["production_holds"], json!([]));
}

#[test]
fn critical_requires_both_actions_and_changed_content_cannot_reuse_acknowledgment() {
    let pair = Pair::new();
    let issuer = pair.labs.join("coordination.json");
    let recipient = pair.owner.join("coordination.json");
    change(
        &issuer,
        |v| v["notices"] = json!([{"id":"LAB-1","severity":"critical","area":"storage","summary":"recheck restore"}]),
    );
    let alert = pair.view();
    let id = alert["notices"][0]["sha256"].clone();
    assert_eq!(alert["blockers"].as_array().unwrap().len(), 2);
    assert_eq!(alert["production_holds"].as_array().unwrap().len(), 2);
    change(&recipient, |v| v["acknowledged"] = json!([id]));
    assert_eq!(pair.view()["ready"], false);
    change(&issuer, |v| v["resolved"] = json!([id]));
    assert_eq!(pair.view()["ready"], true);
    change(&issuer, |v| v["notices"][0]["summary"] = json!("different"));
    assert_eq!(pair.view()["ready"], false);
    change(&issuer, |v| v["notices"] = json!([]));
    assert_eq!(pair.view()["ready"], false);
}

#[test]
fn major_from_production_requires_the_other_project_to_acknowledge() {
    let pair = Pair::new();
    change(&pair.owner.join("coordination.json"), |v| {
        v["notices"] = json!([
        {"id":"PROD-1","severity":"major","area":"upgrade","summary":"new compatibility requirement"}])
    });
    let view = pair.view();
    assert_eq!(view["ready"], false);
    change(&pair.labs.join("coordination.json"), |v| {
        v["acknowledged"] = json!([view["notices"][0]["sha256"]])
    });
    assert_eq!(pair.view()["ready"], true);
}

#[test]
fn new_candidates_are_visible_not_selected_and_anchored_history_cannot_vanish() {
    let pair = Pair::new();
    let head = register(&pair.labs.join("registry"), &pair.source, proposal('b')).unwrap();
    let view = pair.view();
    assert_eq!(view["new_candidates"][0]["sha256"], head);
    assert_eq!(view["source"]["source_sha256"], pair.source);
    assert_eq!(view["ready"], true);
    let build = pair.event(
        "built",
        Action::Built {
            production_revision: "e".repeat(40),
            binary_sha256: "f".repeat(64),
        },
        EMPTY,
    );
    let issue = pair.event(
        "opened",
        Action::Regression {
            case: "bad-restore".into(),
        },
        &build,
    );
    let flagged = pair.view();
    assert_eq!(flagged["ready"], false);
    assert_eq!(
        flagged["installations"]["test"]["open_regressions"][0]["case"],
        "bad-restore"
    );
    change(&pair.labs.join("coordination.json"), |v| {
        v["history_heads"]["test"] = json!(issue)
    });
    pair.event(
        "resolved",
        Action::Resolved {
            case: "bad-restore".into(),
        },
        &issue,
    );
    let resolved = pair.view();
    assert_eq!(resolved["installations"]["test"]["unseen"][LABS], 1);
    assert_eq!(resolved["ready"], true);
    fs::remove_dir_all(pair.owner.join("history/test")).unwrap();
    assert!(status(&pair.labs, &pair.owner).is_err());
}

#[test]
fn reject_missing_misidentified_or_redirected_peer_and_unregistered_selection() {
    let pair = Pair::new();
    assert!(status(&pair.owner, &pair.labs).is_err());
    assert!(status(&pair.labs, &pair.labs).is_err());
    assert!(status(&pair.labs, &pair.owner.join("absent")).is_err());
    let source = pair.owner.join("source.json");
    let saved = pair.owner.join("original");
    fs::rename(&source, &saved).unwrap();
    symlink(&saved, &source).unwrap();
    assert!(status(&pair.labs, &pair.owner).is_err());
    fs::remove_file(&source).unwrap();
    fs::rename(saved, &source).unwrap();
    change(&source, |v| v["revision"] = json!("b".repeat(40)));
    assert!(status(&pair.labs, &pair.owner).is_err());
}
